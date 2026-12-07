# Laporan evaluasi Generate: ENGBRICC (tmp_scope_body_sesudah)

Template: halaman resmi TMP 1644049317 beserta anak SIT 1644049321, UAT 1644049325, DT 1644049347. Sumber: hanya BRD dan Pengembang proyek ini. Pembanding: dokumen QA proyek yang sudah terisi benar. Embedding: tiruan leksikal (tanpa Ollama), jadi angka menilai alur Generate, bukan model embedding.

## Ringkasan skor

| Template | Jumlah field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Tetap dari template | Akurasi | Recall isi |
|---|---|---|---|---|---|---|---|---|---|---|
| tmp | 93 | 5 | 0 | 0 | 1 | 4 | 0 | 83 | 99% | 83% |
| sit | 130 | 0 | 0 | 0 | 4 | 8 | 0 | 118 | 97% | 0% |
| uat | 106 | 0 | 0 | 0 | 3 | 5 | 0 | 98 | 97% | 0% |
| dt | 135 | 0 | 0 | 0 | 2 | 6 | 0 | 127 | 99% | 0% |

Akurasi = (benar + memang tidak diisi + tetap dari template) / jumlah field. Recall isi = benar / semua field yang nilainya ada di BRD/Pengembang.

## Template tmp

Hanya field yang perlu perhatian (salah, terlewat, terisi berlebih) dan yang benar. Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Nilai hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
|  / perencanaan / link #1 | BRD: https://host.example.test/x/DRW5Yw | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card - Module LOSv2 | benar | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... /  |
|  / pengembangan / link #1 | CDP: https://host.example.test/x/d82YYw | CR260403_System Design | benar | CR260403_System Design /  |
| test basis / requirement / information #1 | BRD : https://host.example.test/x/DRW5Yw | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card - Module LOSv2 | benar | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... /  |
| test basis / system design / information #1 | DSN : https://host.example.test/x/ec2YYw | CR260403_System Design | benar | CR260403_System Design /  |
| risk of testing > product risk /  / risk #1 | Pengajuan kartu kredit terkena parameter otomasi yang tidak sesuai |  | terlewat |  |
| items & test scope > feature / requirement /  / in scope #1 | Dashboard URL Referral Pengajuan kartu kredit Update Parameter Prescreen Update Parameter ... | - Update Parameter Prescreen - Update Parameter Dedup LOS - Update Parameter Dedup Host (W... | benar | CR260403_Requirement Traceability Matrix (RTM) / 1. Requirement Traceability Matrix (RTM) |

## Template sit

Hanya field yang perlu perhatian (salah, terlewat, terisi berlebih) dan yang benar. Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Nilai hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process sit > test plan sit > test strategy sit / test data / information #1 | User Portal LOS V2 Data parameter otomasi |  | terlewat |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #1 | User Portal LOS V2 |  | terlewat |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan |  | terlewat |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #3 | Web LOS |  | terlewat |  |

## Template uat

Hanya field yang perlu perhatian (salah, terlewat, terisi berlebih) dan yang benar. Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Nilai hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process uat > test plan uat > test strategy uat / test data / information #1 | User Portal LOS V2 Data parameter otomasi |  | terlewat |  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / test data requirement #1 | User Portal LOS V2 |  | terlewat |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #3 | Web LOS |  | terlewat |  |

## Template dt

Hanya field yang perlu perhatian (salah, terlewat, terisi berlebih) dan yang benar. Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Nilai hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / test data requirement #1 | User Portal LOS V2 |  | terlewat |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #3 | Web LOS |  | terlewat |  |
