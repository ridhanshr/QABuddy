# Laporan pencarian sumber (L1/L2): ENGBRICC

Embedding asli embeddinggemma:latest (cache), batas min_similarity 0.37. Template resmi TMP/SIT/UAT/DT. Sumber hanya BRD dan Pengembang. Recall = benar / (benar + salah + terlewat).

## Skor sebelum vs sesudah

| Run | Field | Benar | Salah sumber | Salah nilai | Terlewat | Terisi berlebih | Recall |
|---|---|---|---|---|---|---|---|
| sebelum, tiruan | 463 | 3 | 0 | 0 | 10 | 0 | 3/13 = 23% |
| sebelum, asli embeddinggemma | 463 | 3 | 0 | 0 | 10 | 0 | 3/13 = 23% |
| sesudah, tiruan | 463 | 3 | 0 | 0 | 10 | 0 | 3/13 = 23% |
| sesudah, asli embeddinggemma | 463 | 3 | 0 | 0 | 10 | 0 | 3/13 = 23% |

Tidak ada perubahan kode aplikasi di tahap ini: data tidak mendukung perbaikan pencarian tanpa menambah isi yang salah (lihat alasan di bawah).

## Diagnosis setiap field terlewat

Kolom 'Pemegang' = chunk sumber yang paling banyak memuat kata gold. Peringkat dan skor = posisi chunk itu untuk query field saat ini. Varian: 0 = nama kolom saja, 1 = nama kolom + teks contoh template, 2 = heading terdekat + nama kolom.

| Template | Field | Gold | Pemegang (halaman / bagian, panjang) | Peringkat, skor (top) | Varian 0 / 1 / 2 | Penyebab |
|---|---|---|---|---|---|---|
| tmp | risk of testing > product risk /  / risk #1 | Pengajuan kartu kredit terkena parameter otomasi yang tidak  | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card... / 2. Kebutuhan Fungsional > 2.1 Proses Bisnis > 2.1.3 Fungsi-Fungsi yang Diharapkan, 800 | rank 72/188 score 0.17 (top 0.36) | rank 28/188 score 0.19 / rank 66/188 score 0.16 / rank 66/188 score 0.16 | risiko ditulis QA (parafrase), tidak ada bagian risiko di sumber |
| sit | ...s sit > test plan sit > test strategy sit / test data / information #1 | User Portal LOS V2 Data parameter otomasi | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card... / 2. Kebutuhan Fungsional > 2.1 Proses Bisnis > 2.1.3 Fungsi-Fungsi yang Diharapkan, 800 | rank 97/188 score 0.17 (top 0.37) | rank 77/188 score 0.21 / rank 37/188 score 0.27 / rank 96/188 score 0.19 | nilai ditulis QA; sumber hanya berbagi kata umum |
| sit | ... > test data requirement & readiness sit /  / test data requirement #1 | User Portal LOS V2 | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card... / 2. Kebutuhan Fungsional > 2.1 Proses Bisnis > 2.1.3 Fungsi-Fungsi yang Diharapkan, 800 | rank 141/188 score 0.15 (top 0.38) | rank 94/188 score 0.20 / rank 29/188 score 0.26 / rank 112/188 score 0.17 | nilai pendek ditulis QA; kata yang sama hanya muncul di baris panjang yang topiknya lain |
| sit | ...nt sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card... / 2. Kebutuhan Fungsional > 2.2 Aturan Bisnis > 2.2.3 Audit Trail Report, 616 | rank 27/188 score 0.28 (top 0.36) | rank 100/188 score 0.16 / rank 100/188 score 0.16 / rank 6/188 score 0.32 | nilai pendek ditulis QA; kata yang sama hanya muncul di baris panjang yang topiknya lain |
| sit | ...st environment requirement and readiness sit /  / hardware software #3 | Web LOS | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card... / 2. Kebutuhan Fungsional > 2.1 Proses Bisnis > 2.1.3 Fungsi-Fungsi yang Diharapkan, 800 | rank 143/188 score 0.14 (top 0.37) | rank 52/188 score 0.21 / rank 32/188 score 0.18 / rank 138/188 score 0.14 | nilai pendek ditulis QA; kata yang sama hanya muncul di baris panjang yang topiknya lain |
| uat | ...s uat > test plan uat > test strategy uat / test data / information #1 | User Portal LOS V2 Data parameter otomasi | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card... / 2. Kebutuhan Fungsional > 2.1 Proses Bisnis > 2.1.3 Fungsi-Fungsi yang Diharapkan, 800 | rank 116/188 score 0.16 (top 0.44) | rank 77/188 score 0.21 / rank 59/188 score 0.24 / rank 117/188 score 0.19 | nilai ditulis QA; sumber hanya berbagi kata umum |
| uat | ... > test data requirement & readiness uat /  / test data requirement #1 | User Portal LOS V2 | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card... / 2. Kebutuhan Fungsional > 2.1 Proses Bisnis > 2.1.3 Fungsi-Fungsi yang Diharapkan, 800 | rank 156/188 score 0.13 (top 0.40) | rank 94/188 score 0.20 / rank 74/188 score 0.25 / rank 126/188 score 0.16 | nilai pendek ditulis QA; kata yang sama hanya muncul di baris panjang yang topiknya lain |
| uat | ...st environment requirement and readiness uat /  / hardware software #3 | Web LOS | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card... / 2. Kebutuhan Fungsional > 2.1 Proses Bisnis > 2.1.3 Fungsi-Fungsi yang Diharapkan, 800 | rank 150/188 score 0.13 (top 0.40) | rank 52/188 score 0.21 / rank 32/188 score 0.18 / rank 131/188 score 0.14 | nilai pendek ditulis QA; kata yang sama hanya muncul di baris panjang yang topiknya lain |
| dt | ...t > test data requirement & readiness dt /  / test data requirement #1 | User Portal LOS V2 | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card... / 2. Kebutuhan Fungsional > 2.1 Proses Bisnis > 2.1.3 Fungsi-Fungsi yang Diharapkan, 800 | rank 162/188 score 0.12 (top 0.38) | rank 94/188 score 0.20 / rank 74/188 score 0.25 / rank 128/188 score 0.14 | nilai pendek ditulis QA; kata yang sama hanya muncul di baris panjang yang topiknya lain |
| dt | ...est environment requirement and readiness dt /  / hardware software #3 | Web LOS | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card... / 2. Kebutuhan Fungsional > 2.1 Proses Bisnis > 2.1.3 Fungsi-Fungsi yang Diharapkan, 800 | rank 156/188 score 0.12 (top 0.37) | rank 52/188 score 0.21 / rank 32/188 score 0.18 / rank 139/188 score 0.13 | nilai pendek ditulis QA; kata yang sama hanya muncul di baris panjang yang topiknya lain |

## Kesimpulan

- Tidak satu pun chunk pemegang masuk 5 besar atau mencapai 0.37 dengan query saat ini.
- Query yang lebih kaya (nama kolom + teks contoh) hanya sekali menaikkan chunk pemegang ke peringkat 1 (CCPIABKKA UAT Test Data, skor 0.45). Chunk itu cerita pengguna 521 karakter, bukan nilai data uji, dan varian yang sama menaikkan chunk lain yang salah ke 0.41-0.45.
- Nilai gold field ini ditulis QA (data uji, perangkat, penanggung jawab, risiko). Nilainya tidak tertulis di BRD/Pengembang, jadi pencarian sumber tidak bisa mengisinya tanpa mengarang.
