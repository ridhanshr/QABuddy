#!/usr/bin/env python3
"""
Memperluas corpus_pages.txt dari remote link isu Jira (peta dokumen project).

Hanya ID halaman, tipe isu, dan key isu yang diambil. Tidak ada isi dokumen/isu yang dicetak.
Kredensial dibaca dari konfigurasi aplikasi QABuddy. Jira dan Confluence diakses read-only.
"""
from __future__ import annotations

import argparse
import json
import re
import shutil
import sys
from pathlib import Path

import requests

ROOT = Path(__file__).resolve().parent
DEFAULT_CONFIG = Path.home() / "AppData" / "Roaming" / "com.qabuddy.desktop" / "qa-buddy-config.json"
EXCLUDE = {"Task", "Sub-task", "Epic", "Bug", "Defect Task"}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--project", required=True, help="Project key Jira, mis. CCEDUR")
    ap.add_argument("--config", default=str(DEFAULT_CONFIG))
    ap.add_argument("--corpus", default=str(ROOT / "corpus_pages.txt"))
    ap.add_argument("--exclude-types", nargs="*", default=sorted(EXCLUDE))
    ap.add_argument("--include-types", nargs="*", help="Jika diisi, hanya tipe ini yang dipakai")
    ap.add_argument("--ca-bundle")
    ap.add_argument("--insecure", action="store_true")
    ap.add_argument("--write", action="store_true", help="Tulis ke corpus (default: hanya tampilkan hitungan)")
    a = ap.parse_args()

    cfg = json.loads(Path(a.config).read_text(encoding="utf-8-sig"))["jira"]
    base = cfg["baseUrl"].rstrip("/")
    if not base.startswith("http"):
        base = "https://" + base
    s = requests.Session()
    s.headers["Accept"] = "application/json"
    if str(cfg.get("authMode", "Bearer")).lower() == "basic":
        s.auth = (cfg.get("username", ""), cfg["token"])
    else:
        s.headers["Authorization"] = f"Bearer {cfg['token']}"
    verify = False if a.insecure else (a.ca_bundle or True)
    if a.insecure:
        requests.packages.urllib3.disable_warnings()

    def get(path, **params):
        r = s.get(base + path, params=params, verify=verify, timeout=60)
        r.raise_for_status()
        return r.json()

    issues, start = [], 0
    while True:
        d = get("/rest/api/2/search", jql=f"project = {a.project} ORDER BY key ASC", startAt=start, maxResults=100, fields="issuetype")
        issues += d["issues"]
        start += len(d["issues"])
        if start >= d["total"] or not d["issues"]:
            break

    found: dict[str, tuple[str, str]] = {}
    for i in issues:
        t = i["fields"]["issuetype"]["name"]
        if a.include_types:
            if t not in a.include_types:
                continue
        elif t in a.exclude_types:
            continue
        try:
            links = get(f"/rest/api/2/issue/{i['key']}/remotelink")
        except requests.HTTPError:
            continue
        for l in links:
            u = str(l.get("object", {}).get("url", ""))
            m = re.search(r"pageId=(\d+)", u) or re.search(r"/pages/(\d+)", u)
            if m and m.group(1) not in found:
                found[m.group(1)] = (t, i["key"])

    corpus = Path(a.corpus)
    existing = []
    if corpus.exists():
        existing = [l.strip() for l in corpus.read_text(encoding="utf-8-sig").splitlines() if l.strip() and not l.startswith("#")]
    new = {k: v for k, v in found.items() if k not in existing}
    by_type: dict[str, int] = {}
    for t, _ in found.values():
        by_type[t] = by_type.get(t, 0) + 1
    print(f"Isu project: {len(issues)} | halaman dari link tipe terpilih: {len(found)} | sudah ada di corpus: {len(found) - len(new)} | baru: {len(new)}")
    for t, n in sorted(by_type.items(), key=lambda x: -x[1]):
        print(f"  {t}: {n}")
    if a.write and new:
        if corpus.exists():
            shutil.copy(corpus, corpus.with_suffix(".txt.bak"))
        with corpus.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n# Ditambahkan dari remote link Jira\n")
            for pid, (t, key) in new.items():
                f.write(f"{pid}\n# ^ {t} {key}\n")
        print(f"Ditulis ke {corpus.name} (cadangan: {corpus.name}.bak)")


if __name__ == "__main__":
    main()
