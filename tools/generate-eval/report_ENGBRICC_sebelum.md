# Laporan evaluasi Generate: ENGBRICC (sebelum)

Template: halaman resmi TMP 1644049317 beserta anak SIT 1644049321, UAT 1644049325, DT 1644049347. Sumber: hanya BRD dan Pengembang proyek ini. Pembanding: dokumen QA proyek yang sudah terisi benar. Embedding: tiruan leksikal (tanpa Ollama), jadi angka menilai alur Generate, bukan model embedding.

## Ringkasan skor

| Template | Jumlah field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Tetap dari template | Akurasi | Recall isi |
|---|---|---|---|---|---|---|---|---|---|---|
| tmp | 84 | 0 | 2 | 0 | 3 | 6 | 6 | 67 | 87% | 0% |
| sit | 131 | 0 | 0 | 0 | 4 | 8 | 0 | 119 | 97% | 0% |
| uat | 107 | 0 | 0 | 0 | 3 | 5 | 0 | 99 | 97% | 0% |
| dt | 132 | 0 | 0 | 1 | 2 | 5 | 0 | 124 | 98% | 0% |

Akurasi = (benar + memang tidak diisi + tetap dari template) / jumlah field. Recall isi = benar / semua field yang nilainya ada di BRD/Pengembang.

## Template tmp

Hanya field yang perlu perhatian (salah, terlewat, terisi berlebih) dan yang benar. Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Nilai hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
|  / perencanaan / link #1 | BRD: https://host.example.test/x/DRW5Yw |  | terlewat |  |
|  / pengembangan / link #1 | CDP: https://host.example.test/x/d82YYw |  | terlewat |  |
|  / test plan / link #1 | https://docs.example.test/sheet/ID/edit?gid=1407416516#gid=1407416516 |  | terlewat |  |
| test basis /  / document name #1 | Requirement * | - BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card - Module LOSv2 (versi 1) | terisi berlebih | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... /  |
| test basis / requirement / information #1 | BRD : https://host.example.test/x/DRW5Yw | - BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card - Module LOSv2 (versi 1) - ... | salah sumber | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... /  |
| test basis /  / document name #2 | System Design * | - BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card - Module LOSv2 (versi 1) | terisi berlebih | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... /  |
| test basis / system design / information #1 | DSN : https://host.example.test/x/ec2YYw | - BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card - Module LOSv2 (versi 1) - ... | salah sumber | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... /  |
| staffing > roles and responsibilities /  /  #1 | Provides an overview of the primary (they are the activity leader) and secondary (they are... | "6 / < Role Lainnya > / < tag nama PIC kontributor grooming >" (Sumber: BRD 2026 04 013 AP... | terisi berlebih | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... / 4. Kontributor Grooming dan Revision History > 4.1 Kontributor Grooming |
| staffing > roles and responsibilities /  /  #2 | In addition, identifies those responsible for providing the test items. | "6 / < Role Lainnya > / < tag nama PIC kontributor grooming >" (Sumber: BRD 2026 04 013 AP... | terisi berlebih | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... / 4. Kontributor Grooming dan Revision History > 4.1 Kontributor Grooming |
| staffing > roles and responsibilities /  /  #3 | They may be participating either full-time or part-time. | "6 / < Role Lainnya > / < tag nama PIC kontributor grooming >" (Sumber: BRD 2026 04 013 AP... | terisi berlebih | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... / 4. Kontributor Grooming dan Revision History > 4.1 Kontributor Grooming |
| staffing > roles and responsibilities /  /  #4 | Dapat dibuat general dan sama untuk setiap project | "6 / < Role Lainnya > / < tag nama PIC kontributor grooming >" (Sumber: BRD 2026 04 013 AP... | terisi berlebih | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... / 4. Kontributor Grooming dan Revision History > 4.1 Kontributor Grooming |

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
| test management process dt > test plan dt > test strategy dt / test data / information #1 | User Portal LOS V2 Production | "5 / As a user portal cc module application los v2 I want membuat link referral pengajuan ... | salah nilai | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... / 2. Kebutuhan Fungsional > 2.1 Proses Bisnis > 2.1.3 Fungsi-Fungsi yang Diharapkan |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / test data requirement #1 | User Portal LOS V2 |  | terlewat |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #3 | Web LOS |  | terlewat |  |
