# Laporan evaluasi Generate dengan embedding asli: ENGBRICC (embeddinggemma:latest)

Template: halaman resmi TMP 1644049317 beserta anak SIT 1644049321, UAT 1644049325, DT 1644049347. Sumber: hanya BRD dan Pengembang proyek ini. Pembanding: dokumen QA proyek yang sudah terisi benar. Batas min_similarity: 0.37 (default aplikasi).

## Ringkasan skor: tiruan vs asli

| Embedder | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| tiruan (leksikal) | 463 | 3 | 0 | 0 | 10 | 25 | 0 | 0 | 3/13 = 23% |
| asli (embeddinggemma:latest) | 463 | 3 | 0 | 0 | 10 | 25 | 0 | 0 | 3/13 = 23% |

Recall = benar / (benar + salah sumber + salah nilai + terlewat). "Memang tidak diisi" tidak dihitung sebagai menang.

### Per template

| Template / embedder | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| tmp tiruan | 92 | 3 | 0 | 0 | 1 | 6 | 0 | 0 | 3/4 = 75% |
| tmp asli | 92 | 3 | 0 | 0 | 1 | 6 | 0 | 0 | 3/4 = 75% |
| sit tiruan | 130 | 0 | 0 | 0 | 4 | 8 | 0 | 0 | 0/4 = 0% |
| sit asli | 130 | 0 | 0 | 0 | 4 | 8 | 0 | 0 | 0/4 = 0% |
| uat tiruan | 106 | 0 | 0 | 0 | 3 | 5 | 0 | 0 | 0/3 = 0% |
| uat asli | 106 | 0 | 0 | 0 | 3 | 5 | 0 | 0 | 0/3 = 0% |
| dt tiruan | 135 | 0 | 0 | 0 | 2 | 6 | 0 | 0 | 0/2 = 0% |
| dt asli | 135 | 0 | 0 | 0 | 2 | 6 | 0 | 0 | 0/2 = 0% |

## Sebaran skor top-hit (embeddinggemma:latest, batas default)

| Kelompok | Sebaran skor top-hit |
|---|---|
| benar (terisi, sesuai gold) | n=2 min 0.51 / p25 0.51 / median 0.63 / p75 0.63 / max 0.63 |
| salah (salah sumber/nilai, terisi berlebih) | - |
| terlewat (gold ada di sumber) | n=10 min 0.36 / p25 0.37 / median 0.38 / p75 0.40 / max 0.44 |
| memang tidak diisi (gold bukan dari sumber) | n=19 min 0.33 / p25 0.37 / median 0.38 / p75 0.40 / max 0.42 |

## Coba batas lain (hanya evaluasi; default aplikasi tidak diubah)

| min_similarity | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| 0.30 | 463 | 4 | 0 | 0 | 10 | 24 | 5 | 5 | 4/14 = 29% |
| 0.33 | 463 | 4 | 0 | 0 | 10 | 24 | 3 | 3 | 4/14 = 29% |
| 0.37 | 463 | 3 | 0 | 0 | 10 | 25 | 0 | 0 | 3/13 = 23% |
| 0.40 | 463 | 3 | 0 | 0 | 10 | 25 | 0 | 0 | 3/13 = 23% |
| 0.45 | 463 | 3 | 0 | 0 | 10 | 25 | 0 | 0 | 3/13 = 23% |
| 0.50 | 463 | 3 | 0 | 0 | 10 | 25 | 0 | 0 | 3/13 = 23% |

## Template tmp (embedding asli)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | Skor top | Sumber |
|---|---|---|---|---|---|
|  / perencanaan / link #1 | BRD: https://host.example.test/x/DRW5Yw |  | memang tidak diisi | - |  |
|  / pengembangan / link #1 | CDP: https://host.example.test/x/d82YYw |  | memang tidak diisi | - |  |
|  / cm / link #1 | No. Tiket : NCM26081412391 Link IRIS : https://host.example.test/HEAT/Default.aspx?Role=ro... |  | memang tidak diisi | - |  |
| test basis / requirement / information #1 | BRD : https://host.example.test/x/DRW5Yw | - BRD 2026 04 013 APP ENG Reengineering Portal BRI Credit Card - Module LOSv2 (versi 1) | benar | 0.51 | BRD 2026 04 013 APP ENG Reengineering Portal BRI C... / 1. Penjelasan Mengenai Sistem Aplikasi / Produk TI |
| test basis / system design / information #1 | DSN : https://host.example.test/x/ec2YYw | - CR260403_Functional Requirement Design - Update Parameter Prescreen (versi 1) - CR260403... | benar | 0.63 | CR260403_Functional Requirement Design - Update Pa... /  |
| risk of testing > product risk /  / risk #1 | Pengajuan kartu kredit terkena parameter otomasi yang tidak sesuai |  | terlewat | 0.36 |  |
| risk of testing > product risk /  / risk level #1 | 122 4ab32c32-bccc-432a-aa22-aaa31d9a88a7 123 c94a9df7-912b-4c3e-b4c7-a86e3775e10e 124 ade1... |  | memang tidak diisi | - |  |
| risk of testing > product risk /  / mitigation #1 | Koordinasi dengan pengembang untuk melakukan pengecekan |  | memang tidak diisi | 0.35 |  |
| risk of testing > project risk /  / risk #1 | Ditemukan bug yang menyebabkan proses testing terhambat dan mempengaruhi timeline Sering T... |  | memang tidak diisi | 0.42 |  |
| items & test scope > feature / requirement /  / in scope #1 | Dashboard URL Referral Pengajuan kartu kredit Update Parameter Prescreen Update Parameter ... | - Update Parameter Prescreen - Update Parameter Dedup LOS - Update Parameter Dedup Host (W... | benar | - | CR260403_Requirement Traceability Matrix (RTM) / 1. Requirement Traceability Matrix (RTM) |

## Template sit (embedding asli)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | Skor top | Sumber |
|---|---|---|---|---|---|
| test management process sit > test plan sit > test strategy sit / test data / information #1 | User Portal LOS V2 Data parameter otomasi |  | terlewat | 0.37 |  |
| dynamic test process sit > test model specification sit > test model & traceability sit /  / test model #1 | Scenario based, Requirement based sesuai dengan |  | memang tidak diisi | 0.36 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #1 | User Portal LOS V2 |  | terlewat | 0.38 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #1 | SIT UAT |  | memang tidak diisi | 0.40 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #2 | Data parameter otomasi |  | memang tidak diisi | 0.38 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / responsibility #2 | Product Tester |  | memang tidak diisi | 0.36 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #2 | SIT UAT |  | memang tidak diisi | 0.40 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan |  | terlewat | 0.36 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / archiving or disposal #2 | Archieved |  | memang tidak diisi | 0.36 |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #1 | SQL Client |  | memang tidak diisi | 0.37 |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #3 | Web LOS |  | terlewat | 0.37 |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #4 | SpreadSheet |  | memang tidak diisi | 0.37 |  |

## Template uat (embedding asli)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | Skor top | Sumber |
|---|---|---|---|---|---|
| test management process uat > test plan uat > test strategy uat / test data / information #1 | User Portal LOS V2 Data parameter otomasi |  | terlewat | 0.44 |  |
| dynamic test process uat > test model specification uat > test model & traceability uat /  / test model #1 | Scenario based, Requirement based sesuai dengan |  | memang tidak diisi | 0.38 |  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / test data requirement #1 | User Portal LOS V2 |  | terlewat | 0.40 |  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / period needed #1 | SIT UAT |  | memang tidak diisi | 0.41 |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #1 | SQL Client |  | memang tidak diisi | 0.40 |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #3 | Web LOS |  | terlewat | 0.40 |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #4 | SpreadSheet |  | memang tidak diisi | 0.40 |  |
| dynamic test process uat > test execution log, result & incident report uat /  /  #6 | Ditemukan incident/ bug pada saat UAT |  | memang tidak diisi | - |  |

## Template dt (embedding asli)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | Skor top | Sumber |
|---|---|---|---|---|---|
| test management process dt > test plan dt > test strategy dt / test level test types / information #1 | Functional / Deployment Test (DT) |  | memang tidak diisi | 0.38 |  |
| test management process dt > test plan dt > test strategy dt / test data / information #1 | User Portal LOS V2 Production |  | memang tidak diisi | 0.39 |  |
| dynamic test process dt > test model specification dt > test model & traceability dt /  / test model #1 | Scenario based, Requirement based sesuai dengan 03-03. ENGBRICC Scenario Detail & Screen C... |  | memang tidak diisi | 0.33 |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / test data requirement #1 | User Portal LOS V2 |  | terlewat | 0.38 |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #1 | SQL Client |  | memang tidak diisi | 0.37 |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #3 | Web LOS |  | terlewat | 0.37 |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #4 | SpreadSheet |  | memang tidak diisi | 0.37 |  |
| dynamic test process dt > test execution log, result & incident report dt /  /  #6 | Ditemukan incident/ bug pada saat DT |  | memang tidak diisi | - |  |
