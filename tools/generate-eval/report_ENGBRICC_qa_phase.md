# Laporan Isian QA per fase: ENGBRICC

Embedding embeddinggemma:latest, batas min_similarity 0.37. Isian QA disimulasikan dari dokumen QA yang benar. Sebelum: satu nilai untuk semua fase (`qa_inputs_shared.json`, format lama, dimigrasi seperti di aplikasi). Sesudah: Data uji, tools dan periode per fase SIT / UAT / DT (`tests/fixtures/gold/engbricc/qa_inputs.json`). Fase dipilih dari template halaman (sit / uat / dt), bukan dari teks. Field PIC, DAST dan Pentest diisi manual oleh user dan tidak dinilai. Halaman Screen Capture tidak diisi dan tidak dinilai.

## Skor: tanpa vs dengan Isian QA

| Run | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| asli, tanpa Isian QA | 463 | 3 | 0 | 0 | 10 | 25 | 0 | 0 | 3/13 = 23% |
| asli, Isian QA satu nilai (sebelum) | 463 | 22 | 0 | 1 | 1 | 14 | 0 | 1 | 22/24 = 92% |
| asli, Isian QA per fase (sesudah) | 463 | 23 | 0 | 0 | 1 | 14 | 0 | 0 | 23/24 = 96% |
| tiruan, Isian QA per fase | 463 | 23 | 0 | 0 | 1 | 14 | 0 | 0 | 23/24 = 96% |

Recall = benar / (benar + salah sumber + salah nilai + terlewat). Nilai dari Isian QA berstatus Suggested: user tetap memilih Accept/Edit/Keep/Reject.

## Test Basis (TMP)

Halaman System Design yang dipilih: ENGBRICC: System Design: CR260403_System Design (page Pengembang, tidak ada child System Design) [1670958457]

| Field | Gold | Generate | Nilai |
|---|---|---|---|
| test basis /  / document name #1 | Requirement * |  | tetap |
| test basis / requirement / information #1 | BRD : https://host.example.test/x/DRW5Yw | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card - Module LOSv2 | benar |
| test basis /  / document name #2 | System Design * |  | tetap |
| test basis / system design / information #1 | DSN : https://host.example.test/x/ec2YYw | CR260403_System Design | benar |

## Field yang diisi dari Isian QA

| Template | Field | Nilai gold | Nilai Generate | Nilai |
|---|---|---|---|---|
| sit | test management process sit > test plan sit > test strategy sit / test data / information #1 | User Portal LOS V2 Data parameter otomasi | User Portal LOS V2, Data parameter otomasi | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #1 | User Portal LOS V2 | User Portal LOS V2, Data parameter otomasi | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #2 | Data parameter otomasi | User Portal LOS V2, Data parameter otomasi | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / responsibility #2 | Product Tester | Product Tester | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #2 | SIT UAT | SIT, UAT | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan | Tidak Dibutuhkan | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / archiving or disposal #2 | Archieved | Archieved | benar |
| sit | dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #1 | SQL Client | SQL Client, Postman, Web LOS, SpreadSheet | benar |
| sit | dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #3 | Web LOS | SQL Client, Postman, Web LOS, SpreadSheet | benar |
| sit | dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #4 | SpreadSheet | SQL Client, Postman, Web LOS, SpreadSheet | benar |
| uat | test management process uat > test plan uat > test strategy uat / test data / information #1 | User Portal LOS V2 Data parameter otomasi | User Portal LOS V2, Data parameter otomasi | benar |
| uat | dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / test data requirement #1 | User Portal LOS V2 | User Portal LOS V2, Data parameter otomasi | benar |
| uat | dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #1 | SQL Client | SQL Client, Postman, Web LOS, SpreadSheet | benar |
| uat | dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #3 | Web LOS | SQL Client, Postman, Web LOS, SpreadSheet | benar |
| uat | dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #4 | SpreadSheet | SQL Client, Postman, Web LOS, SpreadSheet | benar |
| dt | test management process dt > test plan dt > test strategy dt / test data / information #1 | User Portal LOS V2 Production | User Portal LOS V2 Production | benar |
| dt | dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / test data requirement #1 | User Portal LOS V2 | User Portal LOS V2 Production | benar |
| dt | dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #1 | SQL Client | SQL Client, Postman, Web LOS, SpreadSheet | benar |
| dt | dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #3 | Web LOS | SQL Client, Postman, Web LOS, SpreadSheet | benar |
| dt | dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #4 | SpreadSheet | SQL Client, Postman, Web LOS, SpreadSheet | benar |

## Template tmp (dengan Isian QA)

| Field | Nilai gold | Hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
|  / perencanaan / link #1 | BRD: https://host.example.test/x/DRW5Yw |  | memang tidak diisi |  |
|  / pengembangan / link #1 | CDP: https://host.example.test/x/d82YYw |  | memang tidak diisi |  |
|  / cm / link #1 | No. Tiket : NCM26081412391 Link IRIS : https://host.example.test/HEAT/Default.aspx?Role=ro... |  | memang tidak diisi |  |
| test basis / requirement / information #1 | BRD : https://host.example.test/x/DRW5Yw | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card - Module LOSv2 | benar | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... /  |
| test basis / system design / information #1 | DSN : https://host.example.test/x/ec2YYw | CR260403_System Design | benar | CR260403_System Design /  |
| risk of testing > product risk /  / risk #1 | Pengajuan kartu kredit terkena parameter otomasi yang tidak sesuai |  | terlewat |  |
| risk of testing > product risk /  / risk level #1 | 122 4ab32c32-bccc-432a-aa22-aaa31d9a88a7 123 c94a9df7-912b-4c3e-b4c7-a86e3775e10e 124 ade1... |  | memang tidak diisi |  |
| risk of testing > product risk /  / mitigation #1 | Koordinasi dengan pengembang untuk melakukan pengecekan |  | memang tidak diisi |  |
| risk of testing > project risk /  / risk #1 | Ditemukan bug yang menyebabkan proses testing terhambat dan mempengaruhi timeline Sering T... |  | memang tidak diisi |  |
| items & test scope > feature / requirement /  / in scope #1 | Dashboard URL Referral Pengajuan kartu kredit Update Parameter Prescreen Update Parameter ... | - Update Parameter Prescreen - Update Parameter Dedup LOS - Update Parameter Dedup Host (W... | benar | CR260403_Requirement Traceability Matrix (RTM) / 1. Requirement Traceability Matrix (RTM) |

## Template sit (dengan Isian QA)

| Field | Nilai gold | Hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process sit > test plan sit > test strategy sit / test data / information #1 | User Portal LOS V2 Data parameter otomasi | User Portal LOS V2, Data parameter otomasi | benar | Isian QA /  |
| dynamic test process sit > test model specification sit > test model & traceability sit /  / test model #1 | Scenario based, Requirement based sesuai dengan |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #1 | User Portal LOS V2 | User Portal LOS V2, Data parameter otomasi | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #1 | SIT UAT |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #2 | Data parameter otomasi | User Portal LOS V2, Data parameter otomasi | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / responsibility #2 | Product Tester | Product Tester | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #2 | SIT UAT | SIT, UAT | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan | Tidak Dibutuhkan | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / archiving or disposal #2 | Archieved | Archieved | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #1 | SQL Client | SQL Client, Postman, Web LOS, SpreadSheet | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #3 | Web LOS | SQL Client, Postman, Web LOS, SpreadSheet | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #4 | SpreadSheet | SQL Client, Postman, Web LOS, SpreadSheet | benar | Isian QA /  |

## Template uat (dengan Isian QA)

| Field | Nilai gold | Hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process uat > test plan uat > test strategy uat / test data / information #1 | User Portal LOS V2 Data parameter otomasi | User Portal LOS V2, Data parameter otomasi | benar | Isian QA /  |
| dynamic test process uat > test model specification uat > test model & traceability uat /  / test model #1 | Scenario based, Requirement based sesuai dengan |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / test data requirement #1 | User Portal LOS V2 | User Portal LOS V2, Data parameter otomasi | benar | Isian QA /  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / period needed #1 | SIT UAT |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #1 | SQL Client | SQL Client, Postman, Web LOS, SpreadSheet | benar | Isian QA /  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #3 | Web LOS | SQL Client, Postman, Web LOS, SpreadSheet | benar | Isian QA /  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #4 | SpreadSheet | SQL Client, Postman, Web LOS, SpreadSheet | benar | Isian QA /  |
| dynamic test process uat > test execution log, result & incident report uat /  /  #6 | Ditemukan incident/ bug pada saat UAT |  | memang tidak diisi |  |

## Template dt (dengan Isian QA)

| Field | Nilai gold | Hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process dt > test plan dt > test strategy dt / test level test types / information #1 | Functional / Deployment Test (DT) |  | memang tidak diisi |  |
| test management process dt > test plan dt > test strategy dt / test data / information #1 | User Portal LOS V2 Production | User Portal LOS V2 Production | benar | Isian QA /  |
| dynamic test process dt > test model specification dt > test model & traceability dt /  / test model #1 | Scenario based, Requirement based sesuai dengan 03-03. ENGBRICC Scenario Detail & Screen C... |  | memang tidak diisi |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / test data requirement #1 | User Portal LOS V2 | User Portal LOS V2 Production | benar | Isian QA /  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #1 | SQL Client | SQL Client, Postman, Web LOS, SpreadSheet | benar | Isian QA /  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #3 | Web LOS | SQL Client, Postman, Web LOS, SpreadSheet | benar | Isian QA /  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #4 | SpreadSheet | SQL Client, Postman, Web LOS, SpreadSheet | benar | Isian QA /  |
| dynamic test process dt > test execution log, result & incident report dt /  /  #6 | Ditemukan incident/ bug pada saat DT |  | memang tidak diisi |  |
