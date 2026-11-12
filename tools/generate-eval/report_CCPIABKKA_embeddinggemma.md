# Laporan evaluasi Generate dengan embedding asli: CCPIABKKA (embeddinggemma:latest)

Template: halaman resmi TMP 1644049317 beserta anak SIT 1644049321, UAT 1644049325, DT 1644049347. Sumber: hanya BRD dan Pengembang proyek ini. Pembanding: dokumen QA proyek yang sudah terisi benar. Batas min_similarity: 0.37 (default aplikasi).

## Ringkasan skor: tiruan vs asli

| Embedder | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| tiruan (leksikal) | 446 | 1 | 0 | 0 | 11 | 31 | 2 | 2 | 1/12 = 8% |
| asli (embeddinggemma:latest) | 446 | 1 | 0 | 0 | 11 | 31 | 3 | 3 | 1/12 = 8% |

Recall = benar / (benar + salah sumber + salah nilai + terlewat). "Memang tidak diisi" tidak dihitung sebagai menang.

### Per template

| Template / embedder | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| tmp tiruan | 92 | 1 | 0 | 0 | 2 | 3 | 2 | 2 | 1/3 = 33% |
| tmp asli | 92 | 1 | 0 | 0 | 2 | 3 | 2 | 2 | 1/3 = 33% |
| sit tiruan | 113 | 0 | 0 | 0 | 4 | 12 | 0 | 0 | 0/4 = 0% |
| sit asli | 113 | 0 | 0 | 0 | 4 | 12 | 0 | 0 | 0/4 = 0% |
| uat tiruan | 106 | 0 | 0 | 0 | 2 | 9 | 0 | 0 | 0/2 = 0% |
| uat asli | 106 | 0 | 0 | 0 | 2 | 9 | 0 | 0 | 0/2 = 0% |
| dt tiruan | 135 | 0 | 0 | 0 | 3 | 7 | 0 | 0 | 0/3 = 0% |
| dt asli | 135 | 0 | 0 | 0 | 3 | 7 | 1 | 1 | 0/3 = 0% |

## Sebaran skor top-hit (embeddinggemma:latest, batas default)

| Kelompok | Sebaran skor top-hit |
|---|---|
| benar (terisi, sesuai gold) | - |
| salah (salah sumber/nilai, terisi berlebih) | n=3 min 0.37 / p25 0.58 / median 0.58 / p75 0.63 / max 0.63 |
| terlewat (gold ada di sumber) | n=10 min 0.34 / p25 0.36 / median 0.38 / p75 0.38 / max 0.44 |
| memang tidak diisi (gold bukan dari sumber) | n=27 min 0.33 / p25 0.37 / median 0.39 / p75 0.40 / max 0.44 |

## Coba batas lain (hanya evaluasi; default aplikasi tidak diubah)

| min_similarity | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| 0.30 | 446 | 1 | 0 | 0 | 11 | 31 | 10 | 10 | 1/12 = 8% |
| 0.33 | 446 | 1 | 0 | 0 | 11 | 31 | 8 | 8 | 1/12 = 8% |
| 0.37 | 446 | 1 | 0 | 0 | 11 | 31 | 3 | 3 | 1/12 = 8% |
| 0.40 | 446 | 1 | 0 | 0 | 11 | 31 | 2 | 2 | 1/12 = 8% |
| 0.45 | 446 | 1 | 0 | 0 | 11 | 31 | 2 | 2 | 1/12 = 8% |
| 0.50 | 446 | 1 | 0 | 0 | 11 | 31 | 2 | 2 | 1/12 = 8% |

## Template tmp (embedding asli)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | Skor top | Sumber |
|---|---|---|---|---|---|
|  / dast / link #1 | 6144/2026/10/DAST/APS/QCM - CCPIABKKA - Pengembangan Instant Approval BRI Kartu Kredit - D... |  | terlewat | - |  |
| test basis / requirement / information #1 | BRD : | - BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kartu Kredit (versi 1) | terisi berlebih | 0.58 | BRD 2026 043 CONS CDD Pengembangan Instant Approva... / 2. Kebutuhan Fungsional > C. Pengembangan Sistem Aplikasi Back End & Surrounding (LOS, Middleware, dll) > 2.1.4 Laporan yang Diharapkan |
| test basis / system design / information #1 | DSN : | - CR261003_Functional Requirement Design - #1 Enchancement API OA (versi 1) - CR261003_Fun... | terisi berlebih | 0.63 | CR261003_Functional Requirement Design - #1 Enchan... /  |
| risk of testing > product risk /  / risk #1 | Hasil Pre-Screening SLIK tidak sesuai dengan rule bisnis (kolektibilitas, DPD, proxy incom... |  | terlewat | 0.36 |  |
| risk of testing > product risk /  / mitigation #1 | Melakukan SIT/UAT menggunakan seluruh kombinasi rule SLIK, boundary value. |  | memang tidak diisi | 0.39 |  |
| risk of testing > project risk /  / risk #1 | Environment SIT tidak dapat mensimulasikan Pre Screening SLIK |  | memang tidak diisi | 0.42 |  |
| risk of testing > project risk /  / mitigation #1 | Menggunakan Script Patching dari Dev |  | memang tidak diisi | 0.44 |  |
| items & test scope > feature / requirement /  / in scope #1 | Pre-Screening SLIK Bypass pengecekan SLIK di LOS Automasi pengecekan Dukcapil dan ASLI RI/... | - Pre-Screening SLIK - Bypass Pengecekan SLIK di LOS - Automasi Pengecekan Dukcapil dan AS... | benar | - | CR261003_Requirement Traceability Matrix (RTM) / 1. Requirement Traceability Matrix (RTM) |

## Template sit (embedding asli)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | Skor top | Sumber |
|---|---|---|---|---|---|
| test management process sit > test plan sit > test strategy sit / test data / information #1 | Data Nasabah |  | terlewat | 0.34 |  |
| dynamic test process sit > test model specification sit > test model & traceability sit /  / test model #1 | Scenario based, Requirement based sesuai dengan 01-01. CCPIABKKA - Scenario Detail & Scree... |  | memang tidak diisi | 0.36 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #1 | Data Nasabah |  | terlewat | 0.38 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi | 0.39 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #2 | Data Whitelist EDM |  | terlewat | 0.38 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / responsibility #2 | Product Tester |  | memang tidak diisi | 0.36 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #2 | SIT UAT Deployment |  | memang tidak diisi | 0.39 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan |  | terlewat | 0.36 |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / archiving or disposal #2 | Archieved |  | memang tidak diisi | 0.36 |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #1 | DBEaver |  | memang tidak diisi | 0.37 |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi | 0.39 |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #2 | SIT UAT Deployment |  | memang tidak diisi | 0.39 |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #3 | SIT UAT Deployment |  | memang tidak diisi | 0.39 |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #4 | SpreadSheet |  | memang tidak diisi | 0.37 |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #4 | SIT UAT Deployment |  | memang tidak diisi | 0.39 |  |
| dynamic test process sit > test execution log, result & incident report sit /  /  #6 | Ditemukan bug pada saat SIT |  | memang tidak diisi | - |  |

## Template uat (embedding asli)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | Skor top | Sumber |
|---|---|---|---|---|---|
| test management process uat > test plan uat > test strategy uat / test data / information #1 | Data Nasabah Data Whitelist EDM |  | terlewat | 0.44 |  |
| dynamic test process uat > test model specification uat > test model & traceability uat /  / test model #1 | Scenario based, Requirement based sesuai dengan 02-02. CCPIABKKA Screen Capture UAT - QCM ... |  | memang tidak diisi | 0.38 |  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / test data requirement #1 | Data Nasabah |  | terlewat | 0.40 |  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi | 0.41 |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #1 | DBEaver |  | memang tidak diisi | 0.40 |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi | 0.40 |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #2 | SIT UAT Deployment |  | memang tidak diisi | 0.40 |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #3 | SIT UAT Deployment |  | memang tidak diisi | 0.40 |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #4 | SpreadSheet |  | memang tidak diisi | 0.40 |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #4 | SIT UAT Deployment |  | memang tidak diisi | 0.40 |  |
| dynamic test process uat > test execution log, result & incident report uat /  /  #6 | Ditemukan incident/ bug pada saat UAT |  | memang tidak diisi | - |  |

## Template dt (embedding asli)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | Skor top | Sumber |
|---|---|---|---|---|---|
| test management process dt > test plan dt > test strategy dt / exit criteria test completion criteria / information #1 | Pengembangan berjalan sesuai dengan kebutuhan user Tidak ada temuan pada saat test di laku... | "terjadwal Agar Melalui perimeter security yang memadai Agar Business continuity plan ters... | terisi berlebih | 0.37 | CR261003_Non-Functional Requirement Design - Penge... / 1. Design Non Functional Requirement > Application Design Review Form |
| test management process dt > test plan dt > test strategy dt / test data / information #1 | Data Nasabah yang sudah melalui Whitelist EDM |  | terlewat | 0.34 |  |
| dynamic test process dt > test model specification dt > test model & traceability dt /  / test model #1 | Scenario based, Requirement based sesuai dengan 03-03. CCPIABKKA - Screen Capture Deployme... |  | memang tidak diisi | 0.33 |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / test data requirement #1 | Data Nasabah yang sudah melalui Whitelist EDM |  | terlewat | 0.38 |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / responsibility #1 | CRM CDD |  | terlewat | 0.37 |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / period needed #1 | Deployment |  | memang tidak diisi | 0.39 |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / readiness status #1 | 35 Menunggu Engine Whitelist dari EDM Ready |  | memang tidak diisi | - |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #2 | Chrome |  | memang tidak diisi | 0.37 |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #3 | Jmeter |  | memang tidak diisi | 0.37 |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #4 | SpreadSheet |  | memang tidak diisi | 0.37 |  |
| dynamic test process dt > test execution log, result & incident report dt /  /  #6 | Ditemukan incident/ bug pada saat DT |  | memang tidak diisi | - |  |
