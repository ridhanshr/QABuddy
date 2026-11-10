#!/usr/bin/env python3
"""
Evaluasi model embedding lokal untuk AI QA Documentation Assistant (FRD FR-031).

Prinsip privasi:
  * Dokumen dibaca dari Confluence memakai kredensial pada konfigurasi aplikasi
    QABuddy di laptop ini, lalu diproses oleh Ollama lokal (127.0.0.1).
  * Cache halaman dan vektor hanya disimpan di folder `.cache/` (diabaikan git).
  * Berkas di folder `out/` HANYA berisi angka dan ID. Tidak ada isi dokumen.
    Hanya berkas `out/` yang boleh dibagikan atau dibaca oleh asisten AI.

Hanya memakai pustaka standar Python + `requests`.
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import html
import json
import math
import os
import re
import sys
import time
from html.parser import HTMLParser
from pathlib import Path

import requests

ROOT = Path(__file__).resolve().parent
CACHE = ROOT / ".cache"
OUT = ROOT / "out"
DEFAULT_CONFIG = Path(os.environ.get("APPDATA", "")) / "com.qabuddy.desktop" / "qa-buddy-config.json"
DEFAULT_OLLAMA = "http://127.0.0.1:11434"
MAX_CHARS = 1500
MIN_CHUNK_CHARS = 20

# Prompt resmi EmbeddingGemma (model card Google). Model lain tidak memakai prefix.
PREFIXES = {
    "nomic-embed-text": {
        "query": "search_query: ",
        "doc": "search_document: ",
        "sym": "clustering: ",
    },
    "embeddinggemma": {
        "query": "task: search result | query: ",
        "doc": "title: none | text: ",
        "sym": "task: sentence similarity | query: ",
    },
}


def prefix_for(model: str, kind: str) -> str:
    base = model.split(":")[0]
    return PREFIXES.get(base, {}).get(kind, "")


# --------------------------------------------------------------------------- #
# Confluence
# --------------------------------------------------------------------------- #
class Confluence:
    def __init__(self, config_path: Path, verify, offline: bool):
        self.offline = offline
        self.verify = verify
        self.session = requests.Session()
        self.base = ""
        if offline:
            return
        cfg = json.loads(config_path.read_text(encoding="utf-8"))["confluence"]
        self.base = cfg["baseUrl"].rstrip("/")
        if not self.base.startswith("http"):
            self.base = "https://" + self.base
        token = cfg.get("token", "")
        if not token:
            sys.exit("Token Confluence kosong pada konfigurasi aplikasi.")
        if str(cfg.get("authMode", "Bearer")).lower() == "basic":
            self.session.auth = (cfg.get("username", ""), token)
        else:
            self.session.headers["Authorization"] = f"Bearer {token}"
        self.session.headers["Accept"] = "application/json"

    def _get(self, path: str, **params):
        r = self.session.get(self.base + path, params=params, verify=self.verify, timeout=60)
        r.raise_for_status()
        return r.json()

    def page(self, page_id: str) -> dict:
        f = CACHE / "pages" / f"{page_id}.json"
        if f.exists():
            return json.loads(f.read_text(encoding="utf-8-sig"))
        if self.offline:
            sys.exit(f"Halaman {page_id} tidak ada di cache (mode --offline).")
        d = self._get(f"/rest/api/content/{page_id}", expand="body.storage,version")
        data = {
            "id": str(d["id"]),
            "title": d.get("title", ""),
            "version": d.get("version", {}).get("number"),
            "storage": d.get("body", {}).get("storage", {}).get("value", ""),
        }
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_text(json.dumps(data), encoding="utf-8")
        return data

    def children(self, page_id: str) -> list[str]:
        ids, start = [], 0
        while True:
            d = self._get(f"/rest/api/content/{page_id}/child/page", start=start, limit=100)
            res = d.get("results", [])
            ids += [str(x["id"]) for x in res]
            if len(res) < 100:
                return ids
            start += 100


def fetch_all(conf: "Confluence", ids: list[str]) -> list[dict]:
    """Ambil semua halaman; yang gagal (404/403/dll) dilewati dan hanya dihitung."""
    pages, failed = [], {}
    for i in ids:
        try:
            pages.append(conf.page(i))
        except requests.HTTPError as e:
            code = e.response.status_code if e.response is not None else "?"
            failed[code] = failed.get(code, 0) + 1
    if failed:
        print(f"Halaman gagal diambil (dilewati): {failed}")
    return pages

# --------------------------------------------------------------------------- #
# Parsing Confluence Storage Format -> blok teks
# --------------------------------------------------------------------------- #
class BlockParser(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.path: list[str] = []
        self.blocks: list[dict] = []
        self._h_level = 0
        self._h_buf: list[str] = []
        self._buf: list[str] = []
        self._table = 0
        self._row: list[str] = []
        self._cell: list[str] = []
        self._skip = 0

    def _emit(self, kind: str, text: str):
        text = re.sub(r"\s+", " ", text).strip()
        if len(text) >= MIN_CHUNK_CHARS:
            self.blocks.append({"path": list(self.path), "kind": kind, "text": text})

    def handle_starttag(self, tag, attrs):
        if tag in ("script", "style", "ac:parameter", "ac:plain-text-body"):
            self._skip += 1
        elif re.fullmatch(r"h[1-6]", tag):
            self._h_level, self._h_buf = int(tag[1]), []
        elif tag == "table":
            self._table += 1
        elif tag == "tr" and self._table:
            self._row = []
        elif tag in ("td", "th") and self._table:
            self._cell = []
        elif tag in ("p", "li") and not self._table:
            self._buf = []

    def handle_endtag(self, tag):
        if tag in ("script", "style", "ac:parameter", "ac:plain-text-body"):
            self._skip = max(0, self._skip - 1)
        elif re.fullmatch(r"h[1-6]", tag) and self._h_level:
            title = re.sub(r"\s+", " ", "".join(self._h_buf)).strip()
            self.path = self.path[: self._h_level - 1]
            while len(self.path) < self._h_level - 1:
                self.path.append("")
            self.path.append(title)
            self._h_level = 0
        elif tag in ("td", "th") and self._table:
            self._row.append(re.sub(r"\s+", " ", "".join(self._cell)).strip())
            self._cell = []
        elif tag == "tr" and self._table:
            cells = [c for c in self._row if c]
            self._emit("row", " | ".join(cells))
            self._row = []
        elif tag == "table":
            self._table = max(0, self._table - 1)
        elif tag in ("p", "li") and not self._table:
            self._emit("para", "".join(self._buf))
            self._buf = []

    def handle_data(self, data):
        if self._skip:
            return
        if self._h_level:
            self._h_buf.append(data)
        elif self._table:
            self._cell.append(data)
        else:
            self._buf.append(data)


def parse_blocks(page: dict) -> list[dict]:
    p = BlockParser()
    p.feed(page["storage"])
    p.close()
    for b in p.blocks:
        b["page_id"] = page["id"]
        b["title"] = page["title"]
    return p.blocks


def embed_text(b: dict, context: bool) -> str:
    text = b["text"]
    if context:
        trail = " > ".join([b["title"]] + [x for x in b["path"] if x])
        text = f"{trail}\n{text}"
    return text[:MAX_CHARS]


def select(blocks: list[dict], page_id: str, heading: str, contains: str) -> list[dict]:
    out = []
    for b in blocks:
        if b["page_id"] != page_id:
            continue
        if heading and heading.lower() not in [x.lower() for x in b["path"]]:
            continue
        if contains and contains.lower() not in b["text"].lower():
            continue
        out.append(b)
    return out


# --------------------------------------------------------------------------- #
# Embedding (Ollama lokal)
# --------------------------------------------------------------------------- #
class Embedder:
    def __init__(self, model: str, endpoint: str, use_prefix: bool = True):
        if not re.match(r"^https?://(127\.0\.0\.1|localhost|\[::1\])(:\d+)?$", endpoint):
            sys.exit("Endpoint Ollama harus lokal (127.0.0.1/localhost). Dibatalkan demi keamanan data.")
        self.model, self.endpoint = model, endpoint.rstrip("/")
        self.use_prefix = use_prefix
        self.cache_file = CACHE / "vectors" / (model.replace(":", "_") + ".json")
        self.cache: dict[str, list[float]] = {}
        if self.cache_file.exists():
            self.cache = json.loads(self.cache_file.read_text(encoding="utf-8"))
        self.seconds = 0.0
        self.computed = 0

    def _key(self, text: str) -> str:
        return hashlib.sha1(text.encode("utf-8")).hexdigest()

    def embed(self, texts: list[str], kind: str) -> list[list[float]]:
        pre = prefix_for(self.model, kind) if self.use_prefix else ""
        full = [pre + t for t in texts]
        keys = [self._key(t) for t in full]
        missing = [(k, t) for k, t in dict.fromkeys(zip(keys, full)) if k not in self.cache]
        for i in range(0, len(missing), 16):
            batch = missing[i : i + 16]
            t0 = time.time()
            r = requests.post(
                self.endpoint + "/api/embed",
                json={"model": self.model, "input": [t for _, t in batch], "keep_alive": "10m"},
                timeout=600,
            )
            r.raise_for_status()
            self.seconds += time.time() - t0
            for (k, _), v in zip(batch, r.json()["embeddings"]):
                self.cache[k] = v
            self.computed += len(batch)
            print(f"  [{self.model}] embedding {min(i + 16, len(missing))}/{len(missing)}", end="\r", flush=True)
        if missing:
            print()
            self.cache_file.parent.mkdir(parents=True, exist_ok=True)
            self.cache_file.write_text(json.dumps(self.cache), encoding="utf-8")
        return [self.cache[k] for k in keys]


def cos(a: list[float], b: list[float]) -> float:
    dot = sum(x * y for x, y in zip(a, b))
    na = math.sqrt(sum(x * x for x in a))
    nb = math.sqrt(sum(y * y for y in b))
    return dot / (na * nb) if na and nb else 0.0


def mean_vec(vs: list[list[float]]) -> list[float]:
    n = len(vs)
    return [sum(c) / n for c in zip(*vs)]


# --------------------------------------------------------------------------- #
# Evaluasi
# --------------------------------------------------------------------------- #
def read_csv(path: Path) -> list[dict]:
    if not path.exists():
        return []
    with path.open(encoding="utf-8-sig", newline="") as f:
        rows = list(csv.reader(f))
    if not rows:
        return []
    header = [h.strip() for h in rows[0]]
    out = []
    for r in rows[1:]:
        if not r or not any(c.strip() for c in r) or r[0].strip().startswith("#"):
            continue
        r = (r + [""] * len(header))[: len(header)]
        out.append({h: c.strip() for h, c in zip(header, r)})
    return out

def eval_retrieval(emb: Embedder, chunks: list[dict], vecs: list[list[float]], rows: list[dict], context: bool, k: int):
    present = [r for r in rows if r.get("expect_missing", "0") != "1"]
    missing = [r for r in rows if r.get("expect_missing", "0") == "1"]
    qvecs = emb.embed([r["query"] for r in rows], "query")
    details, hits = [], {1: 0, 3: 0, 5: 0}
    rr_sum, top_present, top_missing = 0.0, [], []
    for r, qv in zip(rows, qvecs):
        scored = sorted(((cos(qv, v), i) for i, v in enumerate(vecs)), reverse=True)[:max(k, 5)]
        rank = None
        if r.get("expect_missing", "0") != "1":
            for pos, (_, i) in enumerate(scored, 1):
                c = chunks[i]
                if c["page_id"] == r["gold_page_id"] and (
                    not r.get("gold_heading") or r["gold_heading"].lower() in [x.lower() for x in c["path"]]
                ):
                    rank = pos
                    break
            for t in hits:
                if rank and rank <= t:
                    hits[t] += 1
            rr_sum += 1.0 / rank if rank else 0.0
            top_present.append(scored[0][0])
        else:
            top_missing.append(scored[0][0])
        details.append(
            {
                "case_id": r["case_id"],
                "expect_missing": r.get("expect_missing", "0"),
                "rank_of_gold": rank or "",
                "top1_score": round(scored[0][0], 4),
                "top1_page_id": chunks[scored[0][1]]["page_id"],
            }
        )
    n = len(present) or 1
    # Kalibrasi min_similarity: maksimalkan F1 membedakan "ada jawaban" vs "tidak ada".
    best = {"min_similarity": None, "f1": None}
    if present and missing:
        cand = sorted(set(round(x, 2) for x in top_present + top_missing))
        bf = -1.0
        for t in cand:
            tp = sum(1 for x in top_present if x >= t)
            fp = sum(1 for x in top_missing if x >= t)
            fn = len(top_present) - tp
            f1 = (2 * tp / (2 * tp + fp + fn)) if (2 * tp + fp + fn) else 0.0
            if f1 > bf:
                bf, best = f1, {"min_similarity": t, "f1": round(f1, 3)}
    summary = {
        "cases_with_answer": len(present),
        "cases_without_answer": len(missing),
        "recall_at_1": round(hits[1] / n, 3),
        "recall_at_3": round(hits[3] / n, 3),
        "recall_at_5": round(hits[5] / n, 3),
        "mrr": round(rr_sum / n, 3),
        "top1_score_mean_when_answer_exists": round(sum(top_present) / len(top_present), 3) if top_present else None,
        "top1_score_mean_when_no_answer": round(sum(top_missing) / len(top_missing), 3) if top_missing else None,
        "suggested_min_similarity": best,
    }
    return summary, details


def sweep_classification(pairs: list[tuple[float, str]]):
    """pairs: (similarity, label). Cari threshold example/project dengan akurasi terbaik."""
    grid = [x / 100 for x in range(40, 100)]
    best = (-1.0, None, None)
    for te in grid:
        for tp in grid:
            if tp > te:
                continue
            ok = 0
            for s, lab in pairs:
                pred = "template_example" if s >= te else ("project_data" if s < tp else "ambiguous")
                ok += pred == lab
            acc = ok / len(pairs)
            if acc > best[0] + 1e-9:
                best = (acc, te, tp)
    return {"accuracy": round(best[0], 3), "template_example_threshold": best[1], "project_data_threshold": best[2]}


def eval_classification(emb: Embedder, blocks: list[dict], rows: list[dict], context: bool):
    items, texts = [], []
    for r in rows:
        a = select(blocks, r["page_id"], r.get("heading", ""), r.get("contains", ""))
        b = select(blocks, r["baseline_page_id"], r.get("baseline_heading", r.get("heading", "")), "")
        if not a or not b:
            items.append((r, None))
            continue
        ta = "\n".join(x["text"] for x in a)[:MAX_CHARS]
        tb = "\n".join(x["text"] for x in b)[:MAX_CHARS]
        items.append((r, (ta, tb)))
        texts += [ta, tb]
    vec = dict(zip(texts, emb.embed(texts, "sym"))) if texts else {}
    pairs, details, skipped = [], [], 0
    for r, tt in items:
        if tt is None:
            skipped += 1
            details.append({"case_id": r["case_id"], "similarity": "", "note": "section tidak ditemukan"})
            continue
        s = cos(vec[tt[0]], vec[tt[1]])
        exact = re.sub(r"\s+", " ", tt[0]).lower() == re.sub(r"\s+", " ", tt[1]).lower()
        pairs.append((1.0 if exact else s, r["label"]))
        details.append({"case_id": r["case_id"], "label": r["label"], "similarity": round(s, 4), "exact_match": exact})
    if not pairs:
        return {"evaluated": 0, "skipped": skipped}, details
    out = {"evaluated": len(pairs), "skipped": skipped}
    out.update(sweep_classification(pairs))
    by = {}
    for s, lab in pairs:
        by.setdefault(lab, []).append(s)
    out["mean_similarity_by_label"] = {k: round(sum(v) / len(v), 3) for k, v in by.items()}
    return out, details


def eval_duplicates(emb: Embedder, blocks: list[dict], rows: list[dict]):
    texts, items = [], []
    for r in rows:
        if r.get("text_a") and r.get("text_b"):
            ta, tb = r["text_a"][:MAX_CHARS], r["text_b"][:MAX_CHARS]
            items.append((r, (ta, tb)))
            texts += [ta, tb]
            continue
        a = select(blocks, r["page_id_a"], r.get("heading_a", ""), r.get("contains_a", ""))
        b = select(blocks, r["page_id_b"], r.get("heading_b", ""), r.get("contains_b", ""))
        if not a or not b:
            items.append((r, None))
            continue
        ta, tb = "\n".join(x["text"] for x in a)[:MAX_CHARS], "\n".join(x["text"] for x in b)[:MAX_CHARS]
        items.append((r, (ta, tb)))
        texts += [ta, tb]
    vec = dict(zip(texts, emb.embed(texts, "sym"))) if texts else {}
    scored, details, skipped = [], [], 0
    for r, tt in items:
        if tt is None:
            skipped += 1
            continue
        s = cos(vec[tt[0]], vec[tt[1]])
        lab = r["is_duplicate"] == "1"
        scored.append((s, lab))
        details.append({"pair_id": r["pair_id"], "is_duplicate": int(lab), "similarity": round(s, 4)})
    if not scored or not any(l for _, l in scored):
        return {"evaluated": len(scored), "skipped": skipped, "note": "butuh minimal satu pasangan duplikat"}, details
    best = {"f1": -1.0}
    for t in sorted(set(round(s, 2) for s, _ in scored)):
        tp = sum(1 for s, l in scored if s >= t and l)
        fp = sum(1 for s, l in scored if s >= t and not l)
        fn = sum(1 for s, l in scored if s < t and l)
        prec = tp / (tp + fp) if tp + fp else 0.0
        rec = tp / (tp + fn) if tp + fn else 0.0
        f1 = 2 * prec * rec / (prec + rec) if prec + rec else 0.0
        if f1 > best["f1"]:
            best = {"duplicate_threshold": t, "precision": round(prec, 3), "recall": round(rec, 3), "f1": round(f1, 3)}
    return {"evaluated": len(scored), "skipped": skipped, **best}, details


def write_csv(path: Path, rows: list[dict]):
    if not rows:
        return
    keys = list(dict.fromkeys(k for r in rows for k in r))
    with path.open("w", encoding="utf-8", newline="") as f:
        w = csv.DictWriter(f, fieldnames=keys)
        w.writeheader()
        w.writerows(rows)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--models", nargs="+", default=["embeddinggemma", "bge-m3"])
    ap.add_argument("--corpus", default=str(ROOT / "corpus_pages.txt"), help="Daftar page ID (satu per baris)")
    ap.add_argument("--children", action="store_true", help="Sertakan seluruh halaman anak dari tiap page ID")
    ap.add_argument("--labels-dir", default=str(ROOT / "labels"))
    ap.add_argument("--config", default=str(DEFAULT_CONFIG))
    ap.add_argument("--ollama", default=DEFAULT_OLLAMA)
    ap.add_argument("--ca-bundle", help="Path sertifikat CA internal (PEM)")
    ap.add_argument("--insecure", action="store_true", help="Nonaktifkan verifikasi TLS (tidak disarankan)")
    ap.add_argument("--offline", action="store_true", help="Pakai cache halaman saja, tanpa akses Confluence")
    ap.add_argument("--no-context-prefix", action="store_true", help="Jangan tambahkan judul/heading ke teks chunk")
    ap.add_argument("--top-k", type=int, default=5)
    ap.add_argument("--tag", default="", help="Akhiran nama berkas hasil, mis. _nocontext")
    a = ap.parse_args()

    verify = False if a.insecure else (a.ca_bundle or True)
    if a.insecure:
        requests.packages.urllib3.disable_warnings()
    conf = Confluence(Path(a.config), verify, a.offline)

    ids = [l.strip() for l in Path(a.corpus).read_text(encoding="utf-8-sig").splitlines() if l.strip() and not l.startswith("#")]
    if a.children and not a.offline:
        for i in list(ids):
            ids += conf.children(i)
    ids = list(dict.fromkeys(ids))
    labels = Path(a.labels_dir)
    extra = set()
    for fn, cols in (
        ("retrieval_labels.csv", ["gold_page_id"]),
        ("classification_labels.csv", ["page_id", "baseline_page_id"]),
        ("duplicate_labels.csv", ["page_id_a", "page_id_b"]),
    ):
        for r in read_csv(labels / fn):
            extra |= {r[c] for c in cols if r.get(c)}
    ids = list(dict.fromkeys(ids + sorted(extra)))
    if not ids:
        sys.exit("Tidak ada page ID. Isi corpus_pages.txt atau berkas labels.")

    print(f"Mengambil {len(ids)} halaman ...")
    pages = fetch_all(conf, ids)
    blocks = [b for p in pages for b in parse_blocks(p)]
    print(f"{len(blocks)} blok teks dari {len(pages)} halaman.")

    ret_rows = read_csv(labels / "retrieval_labels.csv")
    cls_rows = read_csv(labels / "classification_labels.csv")
    dup_rows = read_csv(labels / "duplicate_labels.csv")
    OUT.mkdir(exist_ok=True)

    results = {}
    for spec in a.models:
        model, _, flag = spec.partition("@")
        use_prefix = flag != "noprefix"
        label = spec + a.tag
        safe = re.sub(r"[^\w.-]+", "_", label)
        print(f"\n== Model: {label} ==")
        emb = Embedder(model, a.ollama, use_prefix)
        res: dict = {"model": label, "prompt_prefix": use_prefix, "context_prefix": not a.no_context_prefix, "pages": len(pages), "chunks": len(blocks)}
        texts = [embed_text(b, not a.no_context_prefix) for b in blocks]
        t0 = time.time()
        vecs = emb.embed(texts, "doc")
        res["index_seconds_this_run"] = round(emb.seconds, 1)
        res["index_ms_per_chunk_this_run"] = round(1000 * emb.seconds / emb.computed, 1) if emb.computed else None
        res["embedding_dim"] = len(vecs[0]) if vecs else None
        if ret_rows:
            res["retrieval"], d = eval_retrieval(emb, blocks, vecs, ret_rows, not a.no_context_prefix, a.top_k)
            write_csv(OUT / f"detail_retrieval_{safe}.csv", d)
        if cls_rows:
            res["classification"], d = eval_classification(emb, blocks, cls_rows, not a.no_context_prefix)
            write_csv(OUT / f"detail_classification_{safe}.csv", d)
        if dup_rows:
            res["duplicates"], d = eval_duplicates(emb, blocks, dup_rows)
            write_csv(OUT / f"detail_duplicates_{safe}.csv", d)
        results[label] = res
        (OUT / f"summary_{safe}.json").write_text(json.dumps(res, indent=2), encoding="utf-8")

    # Ringkasan pembanding
    lines = ["# Ringkasan evaluasi embedding", "", "Hanya angka dan ID. Tidak ada isi dokumen.", ""]
    lines += ["| Model | Dim | Chunk | Recall@1 | Recall@3 | Recall@5 | MRR | Klasifikasi acc | Duplikat F1 | ms/chunk |", "|---|---|---|---|---|---|---|---|---|---|"]
    for m, r in results.items():
        rt, cl, du = r.get("retrieval", {}), r.get("classification", {}), r.get("duplicates", {})
        lines.append(
            f"| {m} | {r['embedding_dim']} | {r['chunks']} | {rt.get('recall_at_1','-')} | {rt.get('recall_at_3','-')} | "
            f"{rt.get('recall_at_5','-')} | {rt.get('mrr','-')} | {cl.get('accuracy','-')} | {du.get('f1','-')} | "
            f"{r.get('index_ms_per_chunk_this_run','-')} |"
        )
    (OUT / "summary.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("\n" + "\n".join(lines))
    print(f"\nHasil di: {OUT}")


if __name__ == "__main__":
    main()
