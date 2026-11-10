# Evaluasi Embedding Lokal (FRD FR-031)

Mengukur model embedding mana yang paling cocok untuk dokumen QA berbahasa Indonesia/Inggris,
sekaligus menghitung threshold awal (`min_similarity`, `template_example_threshold`,
`project_data_threshold`, `duplicate_threshold`).

## Jaminan privasi

- Dokumen dibaca dari Confluence memakai kredensial pada konfigurasi aplikasi QABuddy
  (`%APPDATA%\com.qabuddy.desktop\qa-buddy-config.json`). Token tidak dicetak.
- Embedding dihitung oleh Ollama lokal. Script menolak endpoint selain `127.0.0.1`/`localhost`.
- `.cache/` berisi isi dokumen dan vektor. Folder ini diabaikan git. Jangan dibagikan.
- `out/` hanya berisi angka dan ID halaman. Hanya isi `out/` yang boleh dibagikan ke asisten AI.

## Persiapan satu kali

```powershell
python -m pip install requests        # jika belum ada
ollama pull embeddinggemma
ollama pull bge-m3
```

Ollama harus berjalan (`ollama list` tidak error).

## Langkah

1. Salin `corpus_pages.example.txt` menjadi `corpus_pages.txt`, isi page ID dokumen satu project
   (BRD, DSN, TMP, SIT, UAT, DT, dll.). Opsional: tambahkan halaman project lain sebagai pengecoh.
2. Di folder `labels/`, salin tiap `*.example.csv` menjadi `*.csv` (tanpa `.example`) dan isi:
   - `retrieval_labels.csv`: 20-30 baris (field TMP dan coverage requirement). Sertakan 3-5 baris
     `expect_missing=1` agar `min_similarity` dapat dikalibrasi.
   - `classification_labels.csv`: 15-20 baris campuran `template_example`, `project_data`, `ambiguous`.
   - `duplicate_labels.csv`: 15-20 pasangan, minimal 5 duplikat dan 5 bukan duplikat.
   File yang tidak ada akan dilewati.
3. Jalankan:

```powershell
cd tools\embedding-eval
python eval_embeddings.py --models embeddinggemma bge-m3
```

Opsi berguna:

| Opsi | Fungsi |
|---|---|
| `--children` | Sertakan semua halaman anak dari tiap page ID |
| `--ca-bundle <pem>` | Sertifikat CA internal jika Confluence memakai CA perusahaan |
| `--insecure` | Matikan verifikasi TLS (hanya jika terpaksa) |
| `--offline` | Pakai cache halaman saja, tanpa akses Confluence |
| `--no-context-prefix` | Embedding tanpa judul/heading di depan teks chunk |
| `--models a b` | Model yang dibandingkan |

4. Lihat `out/summary.md` (perbandingan model) dan `out/summary_<model>.json` (threshold yang disarankan).

## Cara membaca hasil

Target minimum (BRD bagian 22): Recall@5 >= 0,80 untuk retrieval. Pilih model dengan Recall@5 dan
akurasi klasifikasi terbaik, lalu bandingkan `ms/chunk` untuk memperkirakan waktu indexing di laptop.

Catatan: `ms/chunk` pada run pertama mencakup waktu muat model. Jalankan ulang dengan cache untuk
melihat angka stabil (hanya teks baru yang dihitung ulang).

## Prompt per model

`embeddinggemma` memakai prefix resmi dari model card Google:
`task: search result | query: ` (query), `title: none | text: ` (dokumen),
`task: sentence similarity | query: ` (klasifikasi dan duplikat). `bge-m3` tidak memakai prefix.
Model baru dapat ditambahkan pada dictionary `PREFIXES`.
