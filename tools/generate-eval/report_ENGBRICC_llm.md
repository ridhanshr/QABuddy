# Laporan evaluasi Generate dengan LLM (L3): ENGBRICC

Embedding: embeddinggemma:latest. Model chat: gemma3:4b-it-qat (dari Settings). Template resmi TMP 1644049317, SIT 1644049321, UAT 1644049325, DT 1644049347. Sumber: hanya BRD dan Pengembang. Batas min_similarity 0.37. Halaman Screen Capture tidak diisi dan tidak dinilai (0 field dikeluarkan; halaman TMP/SIT/UAT/DT yang dinilai bukan halaman Screen Capture).

## Ringkasan skor: LLM mati vs nyala

| Mode | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| LLM mati | 463 | 23 | 0 | 0 | 1 | 14 | 0 | 0 | 23/24 = 96% |
| LLM nyala | 463 | 23 | 1 | 0 | 0 | 14 | 0 | 1 | 23/24 = 96% |

Recall = benar / (benar + salah sumber + salah nilai + terlewat).

## Langkah LLM

| Ukuran | Nilai |
|---|---|
| Field kandidat (dikirim ke LLM) | 2 |
| Diterima (origin LLM, Suggested) | 1 |
| Ditolak (grounding / format / hanya ulang nama field) | 0 |
| Tidak ditemukan di sumber | 1 |
| Timeout (120 dtk) | 0 |
| Dilewati (LLM berhenti setelah gagal) | 0 |
| Waktu LLM | 71 dtk |
| Waktu total run | 81 dtk |
| Nilai LLM tidak grounded / bukan Suggested | 0 |

## Field risiko (Product / Project Risk)

| Risiko, mode | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| LLM mati | 2 | 0 | 0 | 0 | 1 | 1 | 0 | 0 | 0/1 = 0% |
| LLM nyala | 2 | 0 | 1 | 0 | 0 | 1 | 0 | 1 | 0/1 = 0% |

Panggilan LLM risiko:

- ENGBRICC tmp Risk *: 5 rows -> 5 risiko, 0 tidak grounded
- ENGBRICC tmp Risk *: 0 rows -> Missing

### Draft risiko di samping gold

Kemiripan makna = cosine terbaik antara gold dan satu risiko draft (embeddinggemma, task sentence similarity). Patokan baca: >= 0,80 makna sama, 0,65-0,80 mirip, < 0,65 beda. Nilai di tabel skor tetap dari penilai kata; kemiripan makna hanya informasi.

| Field | Baris sumber | Draft LLM | Gold | Nilai (kata) | Kemiripan makna |
|---|---|---|---|---|---|
| risk of testing > product risk /  / risk #1 | PRESCREEN PARAMETER / Manage Parameter | - Perubahan parameter prescreen dapat menyebabkan kesalahan dalam proses penilaian kredit. - Penginputan parameter dedup LOS/Host dapat menghasilkan data yang duplikat dan memengaruhi akurasi deduplikasi. - Perubahan parameter override scoring dapat mengakibatkan penyesuaian risiko yang tidak tepat bagi nasabah. - Peringatan 'parameter already exist' atau 'priority already exist' dapat menyebabkan pengguna kebingungan dan kesalahan saat memperbarui parameter. - Pengaktifan satu parameter approve dapat secara tidak sengaja menonaktifkan parameter lain yang sebelumnya aktif. | Pengajuan kartu kredit terkena parameter otomasi yang tidak sesuai | salah sumber | 0,77 |
| risk of testing > project risk /  / risk #1 |  |  | Ditemukan bug yang menyebabkan proses testing terhambat dan mempengaruhi timeline Sering Terjadi | memang tidak diisi | - |

## Contoh field (sumber, ekstraksi, LLM, gold)

| Field | Teks sumber | Nilai ekstraksi | Nilai LLM | Nilai gold | Hasil LLM |
|---|---|---|---|---|---|
| risk of testing > product risk /  / risk #1 | PRESCREEN PARAMETER / Manage Parameter |  | - Perubahan parameter prescreen dapat menyebabkan kesalahan dalam proses penilaian kredit.... | Pengajuan kartu kredit terkena parameter otomasi yang tidak sesuai | suggested |
| risk of testing > project risk /  / risk #1 |  |  | - | Ditemukan bug yang menyebabkan proses testing terhambat dan mempengaruhi timeline Sering T... | not found |

## Template tmp (LLM nyala)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | LLM | Sumber |
|---|---|---|---|---|---|
|  / perencanaan / link #1 | BRD: https://host.example.test/x/DRW5Yw |  | memang tidak diisi | - |  |
|  / pengembangan / link #1 | CDP: https://host.example.test/x/d82YYw |  | memang tidak diisi | - |  |
|  / cm / link #1 | No. Tiket : NCM26081412391 Link IRIS : https://host.example.test/HEAT/Default.aspx?Role=ro... |  | memang tidak diisi | - |  |
| test basis / requirement / information #1 | BRD : https://host.example.test/x/DRW5Yw | BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card - Module LOSv2 | benar | - | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... /  |
| test basis / system design / information #1 | DSN : https://host.example.test/x/ec2YYw | CR260403_System Design | benar | - | CR260403_System Design /  |
| risk of testing > product risk /  / risk #1 | Pengajuan kartu kredit terkena parameter otomasi yang tidak sesuai | - Perubahan parameter prescreen dapat menyebabkan kesalahan dalam proses penilaian kredit.... | salah sumber | suggested | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... / 2. Kebutuhan Fungsional > 2.1 Proses Bisnis > 2.1.2 Aktor dan Peran |
| risk of testing > product risk /  / risk level #1 | 122 4ab32c32-bccc-432a-aa22-aaa31d9a88a7 123 c94a9df7-912b-4c3e-b4c7-a86e3775e10e 124 ade1... |  | memang tidak diisi | - |  |
| risk of testing > product risk /  / mitigation #1 | Koordinasi dengan pengembang untuk melakukan pengecekan |  | memang tidak diisi | - |  |
| risk of testing > project risk /  / risk #1 | Ditemukan bug yang menyebabkan proses testing terhambat dan mempengaruhi timeline Sering T... |  | memang tidak diisi | not found |  |
| items & test scope > feature / requirement /  / in scope #1 | Dashboard URL Referral Pengajuan kartu kredit Update Parameter Prescreen Update Parameter ... | - Update Parameter Prescreen - Update Parameter Dedup LOS - Update Parameter Dedup Host (W... | benar | - | CR260403_Requirement Traceability Matrix (RTM) / 1. Requirement Traceability Matrix (RTM) |

## Template sit (LLM nyala)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | LLM | Sumber |
|---|---|---|---|---|---|
| test management process sit > test plan sit > test strategy sit / test data / information #1 | User Portal LOS V2 Data parameter otomasi | User Portal LOS V2, Data parameter otomasi | benar | - | Isian QA /  |
| dynamic test process sit > test model specification sit > test model & traceability sit /  / test model #1 | Scenario based, Requirement based sesuai dengan |  | memang tidak diisi | - |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #1 | User Portal LOS V2 | User Portal LOS V2, Data parameter otomasi | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #1 | SIT UAT |  | memang tidak diisi | - |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #2 | Data parameter otomasi | User Portal LOS V2, Data parameter otomasi | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / responsibility #2 | Product Tester | Product Tester | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #2 | SIT UAT | SIT, UAT | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan | Tidak Dibutuhkan | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / archiving or disposal #2 | Archieved | Archieved | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #1 | SQL Client | SQL Client, Postman, Web LOS, SpreadSheet | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #3 | Web LOS | SQL Client, Postman, Web LOS, SpreadSheet | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #4 | SpreadSheet | SQL Client, Postman, Web LOS, SpreadSheet | benar | - | Isian QA /  |

## Template uat (LLM nyala)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | LLM | Sumber |
|---|---|---|---|---|---|
| test management process uat > test plan uat > test strategy uat / test data / information #1 | User Portal LOS V2 Data parameter otomasi | User Portal LOS V2, Data parameter otomasi | benar | - | Isian QA /  |
| dynamic test process uat > test model specification uat > test model & traceability uat /  / test model #1 | Scenario based, Requirement based sesuai dengan |  | memang tidak diisi | - |  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / test data requirement #1 | User Portal LOS V2 | User Portal LOS V2, Data parameter otomasi | benar | - | Isian QA /  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / period needed #1 | SIT UAT |  | memang tidak diisi | - |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #1 | SQL Client | SQL Client, Postman, Web LOS, SpreadSheet | benar | - | Isian QA /  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #3 | Web LOS | SQL Client, Postman, Web LOS, SpreadSheet | benar | - | Isian QA /  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #4 | SpreadSheet | SQL Client, Postman, Web LOS, SpreadSheet | benar | - | Isian QA /  |
| dynamic test process uat > test execution log, result & incident report uat /  /  #6 | Ditemukan incident/ bug pada saat UAT |  | memang tidak diisi | - |  |

## Template dt (LLM nyala)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | LLM | Sumber |
|---|---|---|---|---|---|
| test management process dt > test plan dt > test strategy dt / test level test types / information #1 | Functional / Deployment Test (DT) |  | memang tidak diisi | - |  |
| test management process dt > test plan dt > test strategy dt / test data / information #1 | User Portal LOS V2 Production | User Portal LOS V2 Production | benar | - | Isian QA /  |
| dynamic test process dt > test model specification dt > test model & traceability dt /  / test model #1 | Scenario based, Requirement based sesuai dengan 03-03. ENGBRICC Scenario Detail & Screen C... |  | memang tidak diisi | - |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / test data requirement #1 | User Portal LOS V2 | User Portal LOS V2 Production | benar | - | Isian QA /  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #1 | SQL Client | SQL Client, Postman, Web LOS, SpreadSheet | benar | - | Isian QA /  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #3 | Web LOS | SQL Client, Postman, Web LOS, SpreadSheet | benar | - | Isian QA /  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #4 | SpreadSheet | SQL Client, Postman, Web LOS, SpreadSheet | benar | - | Isian QA /  |
| dynamic test process dt > test execution log, result & incident report dt /  /  #6 | Ditemukan incident/ bug pada saat DT |  | memang tidak diisi | - |  |
