# Laporan pencarian sumber (L1/L2): CCPIABKKA

Embedding asli embeddinggemma:latest (cache), batas min_similarity 0.37. Template resmi TMP/SIT/UAT/DT. Sumber hanya BRD dan Pengembang. Recall = benar / (benar + salah + terlewat).

## Skor sebelum vs sesudah

| Run | Field | Benar | Salah sumber | Salah nilai | Terlewat | Terisi berlebih | Recall |
|---|---|---|---|---|---|---|---|
| sebelum, tiruan | 446 | 1 | 0 | 0 | 11 | 2 | 1/12 = 8% |
| sebelum, asli embeddinggemma | 446 | 1 | 0 | 0 | 11 | 3 | 1/12 = 8% |
| sesudah, tiruan | 446 | 1 | 0 | 0 | 11 | 2 | 1/12 = 8% |
| sesudah, asli embeddinggemma | 446 | 1 | 0 | 0 | 11 | 3 | 1/12 = 8% |

Tidak ada perubahan kode aplikasi di tahap ini: data tidak mendukung perbaikan pencarian tanpa menambah isi yang salah (lihat alasan di bawah).

## Diagnosis setiap field terlewat

Kolom 'Pemegang' = chunk sumber yang paling banyak memuat kata gold. Peringkat dan skor = posisi chunk itu untuk query field saat ini. Varian: 0 = nama kolom saja, 1 = nama kolom + teks contoh template, 2 = heading terdekat + nama kolom.

| Template | Field | Gold | Pemegang (halaman / bagian, panjang) | Peringkat, skor (top) | Varian 0 / 1 / 2 | Penyebab |
|---|---|---|---|---|---|---|
| tmp |  / dast / link #1 | 6144/2026/10/DAST/APS/QCM - CCPIABKKA - Pengembangan Instant | CR261003_Pengembangan Instant Approval BRI Kartu Kredit / , 88 | rank 320/359 score 0.10 (top 0.35) | rank 320/359 score 0.10 / rank 315/359 score 0.11 / rank 320/359 score 0.10 | nomor tiket DAST dari Jira/QA, bukan teks sumber |
| tmp | risk of testing > product risk /  / risk #1 | Hasil Pre-Screening SLIK tidak sesuai dengan rule bisnis (ko | BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kart... / 2. Kebutuhan Fungsional > C. Pengembangan Sistem Aplikasi Back End & Surrounding (LOS, Middleware, dll), 759 | rank 61/359 score 0.21 (top 0.36) | rank 21/359 score 0.24 / rank 35/359 score 0.22 / rank 28/359 score 0.24 | risiko ditulis QA (parafrase), tidak ada bagian risiko di sumber |
| sit | ...s sit > test plan sit > test strategy sit / test data / information #1 | Data Nasabah | BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kart... / 2. Kebutuhan Fungsional > Tabel A.9, 228 | rank 296/359 score 0.10 (top 0.34) | rank 251/359 score 0.17 / rank 91/359 score 0.28 / rank 278/359 score 0.14 | nilai pendek ditulis QA; kata yang sama hanya muncul di baris panjang yang topiknya lain |
| sit | ... > test data requirement & readiness sit /  / test data requirement #1 | Data Nasabah | BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kart... / 2. Kebutuhan Fungsional > Tabel A.9, 228 | rank 283/359 score 0.13 (top 0.38) | rank 198/359 score 0.19 / rank 68/359 score 0.30 / rank 284/359 score 0.13 | nilai pendek ditulis QA; kata yang sama hanya muncul di baris panjang yang topiknya lain |
| sit | ... > test data requirement & readiness sit /  / test data requirement #2 | Data Whitelist EDM | BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kart... / 2. Kebutuhan Fungsional > A. Pengembangan Automasi Pre-Washed Whitelisted, 521 | rank 74/359 score 0.23 (top 0.38) | rank 48/359 score 0.27 / rank 70/359 score 0.29 / rank 79/359 score 0.23 | nilai pendek ditulis QA; kata yang sama hanya muncul di baris panjang yang topiknya lain |
| sit | ...nt sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan | CR261003_Non-Functional Requirement Design - Pengembangan In... / 1. Design Non Functional Requirement > Application Design Review Form, 447 | rank 142/359 score 0.19 (top 0.36) | rank 292/359 score 0.12 / rank 292/359 score 0.12 / rank 88/359 score 0.24 | nilai pendek ditulis QA; kata yang sama hanya muncul di baris panjang yang topiknya lain |
| uat | ...s uat > test plan uat > test strategy uat / test data / information #1 | Data Nasabah Data Whitelist EDM | BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kart... / 2. Kebutuhan Fungsional > A. Pengembangan Automasi Pre-Washed Whitelisted, 521 | rank 163/359 score 0.16 (top 0.44) | rank 47/359 score 0.25 / rank 1/359 score 0.45 / rank 96/359 score 0.22 | nilai ditulis QA; sumber hanya berbagi kata umum |
| uat | ... > test data requirement & readiness uat /  / test data requirement #1 | Data Nasabah | BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kart... / 2. Kebutuhan Fungsional > Tabel A.9, 228 | rank 289/359 score 0.13 (top 0.40) | rank 198/359 score 0.19 / rank 84/359 score 0.30 / rank 287/359 score 0.12 | nilai pendek ditulis QA; kata yang sama hanya muncul di baris panjang yang topiknya lain |
| dt | ...cess dt > test plan dt > test strategy dt / test data / information #1 | Data Nasabah yang sudah melalui Whitelist EDM | BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kart... / 2. Kebutuhan Fungsional > B. Pengembangan UI/UX di BRImo > Input & Output (Spesifikasi Data / API) > 2. Output, 759 | rank 137/359 score 0.17 (top 0.34) | rank 66/359 score 0.24 / rank 75/359 score 0.24 / rank 142/359 score 0.18 | nilai ditulis QA; sumber hanya berbagi kata umum |
| dt | ...t > test data requirement & readiness dt /  / test data requirement #1 | Data Nasabah yang sudah melalui Whitelist EDM | BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kart... / 2. Kebutuhan Fungsional > B. Pengembangan UI/UX di BRImo > Input & Output (Spesifikasi Data / API) > 2. Output, 759 | rank 158/359 score 0.18 (top 0.38) | rank 98/359 score 0.24 / rank 61/359 score 0.32 / rank 127/359 score 0.18 | nilai ditulis QA; sumber hanya berbagi kata umum |
| dt | ...nment dt > test data requirement & readiness dt /  / responsibility #1 | CRM CDD | BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kart... / 2. Kebutuhan Fungsional > A. Pengembangan Automasi Pre-Washed Whitelisted, 454 | rank 160/359 score 0.16 (top 0.37) | rank 130/359 score 0.13 / rank 96/359 score 0.14 / rank 107/359 score 0.18 | nilai pendek ditulis QA; kata yang sama hanya muncul di baris panjang yang topiknya lain |

## Kesimpulan

- Tidak satu pun chunk pemegang masuk 5 besar atau mencapai 0.37 dengan query saat ini.
- Query yang lebih kaya (nama kolom + teks contoh) hanya sekali menaikkan chunk pemegang ke peringkat 1 (CCPIABKKA UAT Test Data, skor 0.45). Chunk itu cerita pengguna 521 karakter, bukan nilai data uji, dan varian yang sama menaikkan chunk lain yang salah ke 0.41-0.45.
- Nilai gold field ini ditulis QA (data uji, perangkat, penanggung jawab, risiko). Nilainya tidak tertulis di BRD/Pengembang, jadi pencarian sumber tidak bisa mengisinya tanpa mengarang.
