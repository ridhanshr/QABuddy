# Evaluasi Type ITCC

Pembanding: halaman ITCC yang sudah terisi benar. Cara 3 (LLM) ada di report_ITCC_type_llm_odpmdkcpd.md: benar 8 dari 86 (9%), karena hampir semua baris dijawab Mandatory.

## ccpiabkka: BRD + Pengembang

Sumber: 250 potongan teks. Baris dinilai: 123 (89 berpokok topik, 34 inti).

Baris inti (aturan: selalu Mandatory): di referensi Mandatory 34, Not Mandatory 0. Benar 100%.
Baris berpokok topik: Mandatory 0, Not Mandatory 89. Selalu Not Mandatory benar 100%, selalu Mandatory benar 0%.

Cara 1, kata kunci: benar 66 dari 89 (74%); tepat Mandatory 0, salah Mandatory 23, terlewat Mandatory 0.

Cara 2, embedding (embeddinggemma:latest). Tiap sel: benar (tepat Mandatory / salah Mandatory / terlewat Mandatory).

| Batas | A: teks poin saja | B: poin dan induknya |
|---|---|---|
| 0.30 | 45 (51%) (0/44/0) | 37 (42%) (0/52/0) |
| 0.35 | 68 (76%) (0/21/0) | 60 (67%) (0/29/0) |
| 0.40 | 82 (92%) (0/7/0) | 77 (87%) (0/12/0) |
| 0.45 | 86 (97%) (0/3/0) | 87 (98%) (0/2/0) |
| 0.50 | 88 (99%) (0/1/0) | 88 (99%) (0/1/0) |
| 0.55 | 89 (100%) (0/0/0) | 89 (100%) (0/0/0) |
| 0.60 | 89 (100%) (0/0/0) | 89 (100%) (0/0/0) |
| 0.65 | 89 (100%) (0/0/0) | 89 (100%) (0/0/0) |
| 0.70 | 89 (100%) (0/0/0) | 89 (100%) (0/0/0) |
| 0.75 | 89 (100%) (0/0/0) | 89 (100%) (0/0/0) |
| 0.80 | 89 (100%) (0/0/0) | 89 (100%) (0/0/0) |
| 0.85 | 89 (100%) (0/0/0) | 89 (100%) (0/0/0) |

Terbaik: varian A: teks poin saja pada batas 0.55: 89 benar dari 89. Batas dipilih dari data yang sama dengan penilaian, jadi agak optimistis.

Baris yang salah pada hasil terbaik:

| Poin | Referensi | Skor | Potongan sumber terdekat |
|---|---|---|---|

## odpmdkcpd: BRD + Pengembang

Sumber: 273 potongan teks. Baris dinilai: 121 (86 berpokok topik, 35 inti).

Baris inti (aturan: selalu Mandatory): di referensi Mandatory 33, Not Mandatory 2. Benar 94%.
Baris berpokok topik: Mandatory 8, Not Mandatory 78. Selalu Not Mandatory benar 91%, selalu Mandatory benar 9%.

Cara 1, kata kunci: benar 73 dari 86 (85%); tepat Mandatory 2, salah Mandatory 7, terlewat Mandatory 6.

Cara 2, embedding (embeddinggemma:latest). Tiap sel: benar (tepat Mandatory / salah Mandatory / terlewat Mandatory).

| Batas | A: teks poin saja | B: poin dan induknya |
|---|---|---|
| 0.30 | 53 (62%) (4/29/4) | 29 (34%) (5/54/3) |
| 0.35 | 68 (79%) (0/10/8) | 65 (76%) (5/18/3) |
| 0.40 | 75 (87%) (0/3/8) | 72 (84%) (3/9/5) |
| 0.45 | 78 (91%) (0/0/8) | 78 (91%) (2/2/6) |
| 0.50 | 78 (91%) (0/0/8) | 78 (91%) (1/1/7) |
| 0.55 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |
| 0.60 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |
| 0.65 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |
| 0.70 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |
| 0.75 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |
| 0.80 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |
| 0.85 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |

Terbaik: varian A: teks poin saja pada batas 0.45: 78 benar dari 86. Batas dipilih dari data yang sama dengan penilaian, jadi agak optimistis.

Baris yang salah pada hasil terbaik:

| Poin | Referensi | Skor | Potongan sumber terdekat |
|---|---|---|---|
| input null value | Mandatory | 0.30 | Update data batch destruction (checker reject) not found |
| html tag atau karakter yang memungkinkan sql injection (cont | Mandatory | 0.32 | insert data destruction ke table destroy tidak mengirim body request |
| input masking, a.l untuk no rekening, npwp, dll | Mandatory | 0.31 | Insert data destruction ke table destroy dengan card number format lebih dari 19 digit |
| terdapat menu untuk maintenance bisnis parameter (termasuk d | Mandatory | 0.29 | Update data batch destruction (checker approve) |
| terdapat menu atau setting untuk maintenance technical param | Mandatory | 0.30 | Destroy alert dikirimkan ke DTS sesuai dengan block code maintenance (N) |
| untuk trx bulk, input data yang sama dalam 1 file | Mandatory | 0.33 | API DTS - Update Batch |
| upload file yang sama lebih dari 1x | Mandatory | 0.31 | Get file melalui minio |
| apakah verifikasi semua integration test berjalan secara oto | Mandatory | 0.30 | FORM UNIT TESTING (UT) |

## odpmdkcpd: BRD + Pengembang + judul skenario SIT

Sumber: 323 potongan teks. Baris dinilai: 121 (86 berpokok topik, 35 inti).

Baris inti (aturan: selalu Mandatory): di referensi Mandatory 33, Not Mandatory 2. Benar 94%.
Baris berpokok topik: Mandatory 8, Not Mandatory 78. Selalu Not Mandatory benar 91%, selalu Mandatory benar 9%.

Cara 1, kata kunci: benar 74 dari 86 (86%); tepat Mandatory 3, salah Mandatory 7, terlewat Mandatory 5.

Cara 2, embedding (embeddinggemma:latest). Tiap sel: benar (tepat Mandatory / salah Mandatory / terlewat Mandatory).

| Batas | A: teks poin saja | B: poin dan induknya |
|---|---|---|
| 0.30 | 51 (59%) (5/32/3) | 27 (31%) (5/56/3) |
| 0.35 | 68 (79%) (2/12/6) | 59 (69%) (5/24/3) |
| 0.40 | 77 (90%) (2/3/6) | 73 (85%) (4/9/4) |
| 0.45 | 79 (92%) (1/0/7) | 79 (92%) (3/2/5) |
| 0.50 | 78 (91%) (0/0/8) | 78 (91%) (1/1/7) |
| 0.55 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |
| 0.60 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |
| 0.65 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |
| 0.70 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |
| 0.75 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |
| 0.80 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |
| 0.85 | 78 (91%) (0/0/8) | 78 (91%) (0/0/8) |

Terbaik: varian A: teks poin saja pada batas 0.45: 79 benar dari 86. Batas dipilih dari data yang sama dengan penilaian, jadi agak optimistis.

Baris yang salah pada hasil terbaik:

| Poin | Referensi | Skor | Potongan sumber terdekat |
|---|---|---|---|
| input null value | Mandatory | 0.30 | Update data batch destruction (checker reject) not found |
| html tag atau karakter yang memungkinkan sql injection (cont | Mandatory | 0.32 | insert data destruction ke table destroy tidak mengirim body request |
| input masking, a.l untuk no rekening, npwp, dll | Mandatory | 0.31 | Insert data destruction ke table destroy dengan card number format lebih dari 19 digit |
| terdapat menu untuk maintenance bisnis parameter (termasuk d | Mandatory | 0.29 | TRDTS-172 Menu Report Card Destruction tampil di DTS Untuk Semua User |
| terdapat menu atau setting untuk maintenance technical param | Mandatory | 0.32 | TRDTS-172 Menu Report Card Destruction tampil di DTS Untuk Semua User |
| untuk trx bulk, input data yang sama dalam 1 file | Mandatory | 0.40 | TRDTS-183 Upload file tepat di batas ukuran maksimum diterima |
| apakah verifikasi semua integration test berjalan secara oto | Mandatory | 0.30 | FORM UNIT TESTING (UT) |

