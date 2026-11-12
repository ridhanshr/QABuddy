#!/usr/bin/env python3
"""
Membuat draft label evaluasi (SINTETIS) secara lokal, tanpa membagikan isi dokumen.

Cara kerja:
  * Halaman dibaca dari Confluence (kredensial konfigurasi QABuddy) atau dari cache.
  * Pertanyaan/parafrase dibuat oleh LLM lokal (Ollama 127.0.0.1). Tidak ada data keluar laptop.
  * Layar hanya menampilkan JUMLAH. Isi dokumen tidak pernah dicetak.
  * Hasil ditulis ke labels/*.csv (berisi teks dokumen, diabaikan git, JANGAN dibagikan).

Jenis label:
  retrieval      : LLM menulis pertanyaan dari satu potongan dokumen -> gold = halaman + heading potongan itu.
                   Ditambah 5 pertanyaan di luar topik (expect_missing=1) untuk kalibrasi min_similarity.
  duplicates     : pasangan positif = potongan asli vs parafrase LLM. Negatif = kalimat LLM bertopik sama
                   tetapi berbeda makna (hard negative) + pasangan acak antar halaman.
  classification : HANYA jika ada halaman yang judulnya memuat "template" (baseline). Label diturunkan dari
                   kemiripan kata (Jaccard), bukan dari embedding, agar tidak sirkular.

Keterbatasan: label sintetis bukan pengganti penilaian manusia. Periksa sampel 10-20% (kolom review_*).
"""
from __future__ import annotations

import argparse
import csv
import random
import re
import sys
from pathlib import Path

import requests

sys.path.insert(0, str(Path(__file__).resolve().parent))
import eval_embeddings as ev  # noqa: E402

OFF_TOPIC = [
    "Apa menu makan siang di kantin hari ini?",
    "Bagaimana prosedur pengajuan cuti tahunan karyawan?",
    "Berapa harga lisensi perangkat lunak desain grafis dari vendor?",
    "Kapan jadwal libur nasional tahun depan?",
    "Bagaimana cara mengatur ulang kata sandi email pribadi?",
]


def local_only(endpoint: str):
    if not re.match(r"^https?://(127\.0\.0\.1|localhost|\[::1\])(:\d+)?$", endpoint):
        sys.exit("Endpoint Ollama harus lokal (127.0.0.1/localhost).")


def llm(endpoint: str, model: str, prompt: str, num_predict: int = 90) -> str:
    r = requests.post(
        endpoint.rstrip("/") + "/api/generate",
        json={
            "model": model,
            "prompt": prompt,
            "stream": False,
            "keep_alive": "10m",
            "options": {"temperature": 0.3, "num_predict": num_predict},
        },
        timeout=900,
    )
    r.raise_for_status()
    lines = [l.strip() for l in r.json().get("response", "").strip().splitlines() if l.strip()]
    return lines[0].strip(" \"'*-") if lines else ""


def tokens(s: str) -> set[str]:
    return {w for w in re.findall(r"\w+", s.lower()) if len(w) > 2}


def jaccard(a: str, b: str) -> float:
    x, y = tokens(a), tokens(b)
    return len(x & y) / len(x | y) if x and y else 0.0


def last_heading(path: list[str]) -> str:
    for h in reversed(path):
        if h:
            return h
    return ""


def pick(blocks: list[dict], n: int, rng: random.Random, lo: int, hi: int, need_heading: bool,
         exclude: frozenset = frozenset()) -> list[dict]:
    """Ambil n blok, bergiliran antar halaman agar merata."""
    seen, by_page = set(), {}
    for b in blocks:
        t = b["text"]
        if not (lo <= len(t) <= hi) or t in seen or b["kind"] not in ("para", "row") or t[:160] in exclude:
            continue
        if need_heading and not last_heading(b["path"]):
            continue
        seen.add(t)
        by_page.setdefault(b["page_id"], []).append(b)
    for v in by_page.values():
        rng.shuffle(v)
    out, pages = [], list(by_page)
    while len(out) < n and any(by_page.values()):
        for p in pages:
            if by_page[p] and len(out) < n:
                out.append(by_page[p].pop())
    return out


def write(path: Path, header: list[str], rows: list[dict]):
    path.parent.mkdir(exist_ok=True)
    with path.open("w", encoding="utf-8", newline="") as f:
        w = csv.DictWriter(f, fieldnames=header, extrasaction="ignore")
        w.writeheader()
        w.writerows(rows)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--corpus", default=str(ev.ROOT / "corpus_pages.txt"))
    ap.add_argument("--children", action="store_true")
    ap.add_argument("--config", default=str(ev.DEFAULT_CONFIG))
    ap.add_argument("--ollama", default=ev.DEFAULT_OLLAMA)
    ap.add_argument("--llm", default="gemma3:4b-it-qat")
    ap.add_argument("--ca-bundle")
    ap.add_argument("--insecure", action="store_true")
    ap.add_argument("--offline", action="store_true")
    ap.add_argument("--n-retrieval", type=int, default=25)
    ap.add_argument("--n-dup", type=int, default=8, help="jumlah pasangan positif (negatif dibuat 1:1 + acak)")
    ap.add_argument("--seed", type=int, default=7)
    ap.add_argument("--dry-run", action="store_true", help="Hanya hitung halaman/blok, tanpa memanggil LLM")
    ap.add_argument("--retrieval-only", action="store_true", help="Hanya buat label retrieval")
    ap.add_argument("--retrieval-out", default="retrieval_labels.csv", help="Nama berkas di folder labels/")
    ap.add_argument("--exclude-from", help="Berkas label retrieval yang kutipannya tidak boleh dipakai lagi")
    ap.add_argument("--no-offtopic", action="store_true", help="Jangan tambahkan pertanyaan di luar topik")
    a = ap.parse_args()
    local_only(a.ollama)
    rng = random.Random(a.seed)

    verify = False if a.insecure else (a.ca_bundle or True)
    if a.insecure:
        requests.packages.urllib3.disable_warnings()
    conf = ev.Confluence(Path(a.config), verify, a.offline)
    ids = [l.strip() for l in Path(a.corpus).read_text(encoding="utf-8-sig").splitlines() if l.strip() and not l.startswith("#")]
    if a.children and not a.offline:
        for i in list(ids):
            ids += conf.children(i)
    ids = list(dict.fromkeys(ids))
    pages = ev.fetch_all(conf, ids)
    blocks = [b for p in pages for b in ev.parse_blocks(p)]
    templ_ids = {p["id"] for p in pages if "template" in p["title"].lower()}
    content = [b for b in blocks if b["page_id"] not in templ_ids]
    print(f"Halaman: {len(pages)} (template terdeteksi: {len(templ_ids)}) | blok teks: {len(blocks)} | blok non-template: {len(content)}")
    if a.dry_run:
        return
    if len(content) < 10:
        sys.exit("Blok teks terlalu sedikit untuk membuat label.")

    # ---- Retrieval ------------------------------------------------------
    exclude = frozenset()
    if a.exclude_from:
        with open(a.exclude_from, encoding="utf-8-sig", newline="") as f:
            exclude = frozenset(r.get("review_source", "") for r in csv.DictReader(f) if r.get("review_source"))
    cand = pick(content, a.n_retrieval, rng, 60, 500, need_heading=True, exclude=exclude)
    ret, skipped = [], 0
    for i, b in enumerate(cand, 1):
        q = llm(
            a.ollama, a.llm,
            "Berikut sebuah potongan dokumen QA.\n\nPotongan:\n" + b["text"] +
            "\n\nTulis SATU pertanyaan singkat (maksimal 20 kata, bahasa Indonesia) yang jawabannya ada pada potongan "
            "tersebut, seperti yang akan ditanyakan seorang QA saat mencari informasi. Gunakan kata-kata sendiri dan "
            "jangan menyalin frasa dari potongan. Tulis hanya pertanyaannya.",
        )
        if len(q) < 12 or jaccard(q, b["text"]) > 0.8:
            skipped += 1
            continue
        ret.append({
            "case_id": f"R{len(ret) + 1:03d}", "query": q, "gold_page_id": b["page_id"],
            "gold_heading": last_heading(b["path"]), "expect_missing": "0",
            "review_source": b["text"][:160],
        })
        print(f"  retrieval {i}/{len(cand)}", end="\r", flush=True)
    n_answer = len(ret)
    if not a.no_offtopic:
        for q in OFF_TOPIC:
            ret.append({"case_id": f"R{len(ret) + 1:03d}", "query": q, "gold_page_id": "", "gold_heading": "",
                        "expect_missing": "1", "review_source": ""})
    write(ev.ROOT / "labels" / a.retrieval_out,
          ["case_id", "query", "gold_page_id", "gold_heading", "expect_missing", "review_source"], ret)
    print(f"\n{a.retrieval_out}: {len(ret)} baris ({n_answer} dengan jawaban, {len(ret) - n_answer} tanpa jawaban, {skipped} dibuang)")
    if a.retrieval_only:
        return

    # ---- Duplicates -----------------------------------------------------
    src = pick(content, a.n_dup, rng, 40, 300, need_heading=False)
    dup, k = [], 0

    def add(ta, tb, is_dup):
        nonlocal k
        k += 1
        dup.append({"pair_id": f"D{k:03d}", "page_id_a": "", "heading_a": "", "contains_a": "", "page_id_b": "",
                    "heading_b": "", "contains_b": "", "is_duplicate": "1" if is_dup else "0",
                    "text_a": ta, "text_b": tb})

    for i, b in enumerate(src, 1):
        para = llm(a.ollama, a.llm,
                   "Tulis ulang kalimat berikut dengan kata-kata berbeda tetapi makna dan detail identik (angka, nama "
                   "sistem, dan role tidak boleh berubah). Tulis hanya hasilnya.\n\n" + b["text"], 120)
        hard = llm(a.ollama, a.llm,
                   "Tulis SATU kalimat baru tentang topik yang sama dengan kalimat berikut, tetapi menjelaskan atau menguji "
                   "hal yang BERBEDA (bukan duplikat). Gunakan gaya bahasa yang mirip. Tulis hanya hasilnya.\n\n" + b["text"], 120)
        if len(para) >= 15 and jaccard(para, b["text"]) < 0.9:
            add(b["text"], para, True)
        if len(hard) >= 15 and jaccard(hard, b["text"]) < 0.9:
            add(b["text"], hard, False)
        print(f"  duplicates {i}/{len(src)}", end="\r", flush=True)
    others = [b for b in content if 40 <= len(b["text"]) <= 300]
    for _ in range(min(5, len(src))):
        x, y = rng.sample(others, 2)
        if x["page_id"] != y["page_id"] and jaccard(x["text"], y["text"]) < 0.3:
            add(x["text"], y["text"], False)
    write(ev.ROOT / "labels" / "duplicate_labels.csv",
          ["pair_id", "page_id_a", "heading_a", "contains_a", "page_id_b", "heading_b", "contains_b", "is_duplicate", "text_a", "text_b"], dup)
    pos = sum(1 for r in dup if r["is_duplicate"] == "1")
    print(f"\nduplicate_labels.csv: {len(dup)} pasangan ({pos} duplikat, {len(dup) - pos} bukan)")

    # ---- Classification (hanya jika ada baseline template) ---------------
    cls = []
    if templ_ids:
        def sections(pid):
            d = {}
            for b in blocks:
                if b["page_id"] == pid:
                    h = last_heading(b["path"])
                    if h:
                        d.setdefault(h, []).append(b["text"])
            return {h: "\n".join(v) for h, v in d.items()}

        base = {t: sections(t) for t in templ_ids}
        for p in pages:
            if p["id"] in templ_ids:
                continue
            mine = sections(p["id"])
            best = max(base, key=lambda t: len(set(base[t]) & set(mine)))
            for h in set(base[best]) & set(mine):
                if not base[best][h] or not mine[h]:
                    continue
                j = jaccard(mine[h], base[best][h])
                same = re.sub(r"\s+", " ", mine[h]).lower() == re.sub(r"\s+", " ", base[best][h]).lower()
                label = "template_example" if (same or j >= 0.9) else "project_data" if j <= 0.2 else "ambiguous" if 0.4 <= j <= 0.7 else None
                if label:
                    cls.append({"case_id": "", "page_id": p["id"], "heading": h, "contains": "",
                                "baseline_page_id": best, "baseline_heading": h, "label": label})
        rng.shuffle(cls)
        per, kept = {}, []
        for r in cls:
            if per.get(r["label"], 0) < 8:
                per[r["label"]] = per.get(r["label"], 0) + 1
                kept.append(r)
        for n, r in enumerate(kept, 1):
            r["case_id"] = f"C{n:03d}"
        cls = kept
        write(ev.ROOT / "labels" / "classification_labels.csv",
              ["case_id", "page_id", "heading", "contains", "baseline_page_id", "baseline_heading", "label"], cls)
        print(f"classification_labels.csv: {len(cls)} baris {per}")
    else:
        print("classification_labels.csv: dilewati (tidak ada halaman baseline yang judulnya memuat 'template')")


if __name__ == "__main__":
    main()
