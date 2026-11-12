# Laporan evaluasi Generate: CCPIABKKA (sesudah)

Template: halaman resmi TMP 1644049317 beserta anak SIT 1644049321, UAT 1644049325, DT 1644049347. Sumber: hanya BRD dan Pengembang proyek ini. Pembanding: dokumen QA proyek yang sudah terisi benar. Embedding: tiruan leksikal (tanpa Ollama), jadi angka menilai alur Generate, bukan model embedding.

## Ringkasan skor

| Template | Jumlah field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Tetap dari template | Akurasi | Recall isi |
|---|---|---|---|---|---|---|---|---|---|---|
| tmp | 92 | 1 | 0 | 0 | 2 | 4 | 2 | 83 | 96% | 33% |
| sit | 113 | 1 | 1 | 0 | 2 | 12 | 0 | 97 | 97% | 25% |
| uat | 106 | 1 | 0 | 0 | 1 | 9 | 0 | 95 | 99% | 50% |
| dt | 135 | 0 | 1 | 0 | 2 | 7 | 1 | 124 | 97% | 0% |

Akurasi = (benar + memang tidak diisi + tetap dari template) / jumlah field. Recall isi = benar / semua field yang nilainya ada di BRD/Pengembang.

## Template tmp

Hanya field yang perlu perhatian (salah, terlewat, terisi berlebih) dan yang benar. Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Nilai hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
|  / dast / link #1 | 6144/2026/10/DAST/APS/QCM - CCPIABKKA - Pengembangan Instant Approval BRI Kartu Kredit - D... |  | terlewat |  |
| test basis / requirement / information #1 | BRD : | - BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kartu Kredit (versi 1) | terisi berlebih | BRD 2026 043 CONS CDD Pengembangan Instant Approva... /  |
| test basis / system design / information #1 | DSN : | - CR261003_Functional Requirement Design - #1 Enchancement API OA (versi 1) - CR261003_Fun... | terisi berlebih | CR261003_Functional Requirement Design - #1 Enchan... /  |
| risk of testing > product risk /  / risk #1 | Hasil Pre-Screening SLIK tidak sesuai dengan rule bisnis (kolektibilitas, DPD, proxy incom... |  | terlewat |  |
| items & test scope > feature / requirement /  / in scope #1 | Pre-Screening SLIK Bypass pengecekan SLIK di LOS Automasi pengecekan Dukcapil dan ASLI RI/... | - Pre-Screening SLIK - Bypass Pengecekan SLIK di LOS - Automasi Pengecekan Dukcapil dan AS... | benar | CR261003_Requirement Traceability Matrix (RTM) / 1. Requirement Traceability Matrix (RTM) |

## Template sit

Hanya field yang perlu perhatian (salah, terlewat, terisi berlebih) dan yang benar. Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Nilai hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process sit > test plan sit > test strategy sit / test data / information #1 | Data Nasabah |  | terlewat |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #1 | Data Nasabah | "40 / Nama Emergency Contact / Nama kontak darurat / emergencyName / ANDI / Editable / Dat... | benar | BRD 2026 043 CONS CDD Pengembangan Instant Approva... / 2. Kebutuhan Fungsional > C. Pengembangan Sistem Aplikasi Back End & Surrounding (LOS, Middleware, dll) > 2.1.4 Laporan yang Diharapkan > 10.0.0.1 Metadata |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #2 | Data Whitelist EDM | "40 / Nama Emergency Contact / Nama kontak darurat / emergencyName / ANDI / Editable / Dat... | salah sumber | BRD 2026 043 CONS CDD Pengembangan Instant Approva... / 2. Kebutuhan Fungsional > C. Pengembangan Sistem Aplikasi Back End & Surrounding (LOS, Middleware, dll) > 2.1.4 Laporan yang Diharapkan > 10.0.0.1 Metadata |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan |  | terlewat |  |

## Template uat

Hanya field yang perlu perhatian (salah, terlewat, terisi berlebih) dan yang benar. Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Nilai hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process uat > test plan uat > test strategy uat / test data / information #1 | Data Nasabah Data Whitelist EDM |  | terlewat |  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / test data requirement #1 | Data Nasabah | "40 / Nama Emergency Contact / Nama kontak darurat / emergencyName / ANDI / Editable / Dat... | benar | BRD 2026 043 CONS CDD Pengembangan Instant Approva... / 2. Kebutuhan Fungsional > C. Pengembangan Sistem Aplikasi Back End & Surrounding (LOS, Middleware, dll) > 2.1.4 Laporan yang Diharapkan > 10.0.0.1 Metadata |

## Template dt

Hanya field yang perlu perhatian (salah, terlewat, terisi berlebih) dan yang benar. Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Nilai hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process dt > test plan dt > test strategy dt / test data / information #1 | Data Nasabah yang sudah melalui Whitelist EDM |  | terlewat |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  /  #7 | 1 | "40 / Nama Emergency Contact / Nama kontak darurat / emergencyName / ANDI / Editable / Dat... | terisi berlebih | BRD 2026 043 CONS CDD Pengembangan Instant Approva... / 2. Kebutuhan Fungsional > C. Pengembangan Sistem Aplikasi Back End & Surrounding (LOS, Middleware, dll) > 2.1.4 Laporan yang Diharapkan > 10.0.0.1 Metadata |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / test data requirement #1 | Data Nasabah yang sudah melalui Whitelist EDM | "40 / Nama Emergency Contact / Nama kontak darurat / emergencyName / ANDI / Editable / Dat... | salah sumber | BRD 2026 043 CONS CDD Pengembangan Instant Approva... / 2. Kebutuhan Fungsional > C. Pengembangan Sistem Aplikasi Back End & Surrounding (LOS, Middleware, dll) > 2.1.4 Laporan yang Diharapkan > 10.0.0.1 Metadata |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / responsibility #1 | CRM CDD |  | terlewat |  |
