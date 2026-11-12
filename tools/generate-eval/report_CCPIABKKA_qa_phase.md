# Laporan Isian QA per fase: CCPIABKKA

Embedding embeddinggemma:latest, batas min_similarity 0.37. Isian QA disimulasikan dari dokumen QA yang benar. Sebelum: satu nilai untuk semua fase (`qa_inputs_shared.json`, format lama, dimigrasi seperti di aplikasi). Sesudah: Data uji, tools dan periode per fase SIT / UAT / DT (`tests/fixtures/gold/ccpiabkka/qa_inputs.json`). Fase dipilih dari template halaman (sit / uat / dt), bukan dari teks. Field PIC, DAST dan Pentest diisi manual oleh user dan tidak dinilai. Halaman Screen Capture tidak diisi dan tidak dinilai.

## Skor: tanpa vs dengan Isian QA

| Run | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| asli, tanpa Isian QA | 446 | 3 | 0 | 0 | 10 | 31 | 0 | 0 | 3/13 = 23% |
| asli, Isian QA satu nilai (sebelum) | 446 | 14 | 0 | 0 | 2 | 28 | 0 | 0 | 14/16 = 88% |
| asli, Isian QA per fase (sesudah) | 446 | 20 | 0 | 0 | 1 | 23 | 0 | 0 | 20/21 = 95% |
| tiruan, Isian QA per fase | 446 | 20 | 0 | 0 | 1 | 23 | 0 | 0 | 20/21 = 95% |

Recall = benar / (benar + salah sumber + salah nilai + terlewat). Nilai dari Isian QA berstatus Suggested: user tetap memilih Accept/Edit/Keep/Reject.

## Test Basis (TMP)

Halaman System Design yang dipilih: CCPIABKKA: System Design: CR261003_System Design (child page) [2191420994]

| Field | Gold | Generate | Nilai |
|---|---|---|---|
| test basis /  / document name #1 | Requirement * |  | tetap |
| test basis / requirement / information #1 | BRD : | BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kartu Kredit | benar |
| test basis /  / document name #2 | System Design * |  | tetap |
| test basis / system design / information #1 | DSN : | CR261003_System Design | benar |

## Field yang diisi dari Isian QA

| Template | Field | Nilai gold | Nilai Generate | Nilai |
|---|---|---|---|---|
| sit | test management process sit > test plan sit > test strategy sit / test data / information #1 | Data Nasabah | Data Nasabah, Data Whitelist EDM | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #1 | Data Nasabah | Data Nasabah, Data Whitelist EDM | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #2 | Data Whitelist EDM | Data Nasabah, Data Whitelist EDM | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / responsibility #2 | Product Tester | Product Tester | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #2 | SIT UAT Deployment | SIT, UAT, Deployment | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan | Tidak Dibutuhkan | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / archiving or disposal #2 | Archieved | Archieved | benar |
| sit | dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #1 | DBEaver | DBEaver, Postman, Chrome, SpreadSheet | benar |
| sit | dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #4 | SpreadSheet | DBEaver, Postman, Chrome, SpreadSheet | benar |
| uat | test management process uat > test plan uat > test strategy uat / test data / information #1 | Data Nasabah Data Whitelist EDM | Data Nasabah, Data Whitelist EDM | benar |
| uat | dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / test data requirement #1 | Data Nasabah | Data Nasabah, Data Whitelist EDM | benar |
| uat | dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #1 | DBEaver | DBEaver, Postman, Chrome, SpreadSheet | benar |
| uat | dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #4 | SpreadSheet | DBEaver, Postman, Chrome, SpreadSheet | benar |
| dt | test management process dt > test plan dt > test strategy dt / test data / information #1 | Data Nasabah yang sudah melalui Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar |
| dt | dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / test data requirement #1 | Data Nasabah yang sudah melalui Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar |
| dt | dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / responsibility #1 | CRM CDD | CRM CDD | benar |
| dt | dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #2 | Chrome | HeidiSQL, Chrome, Jmeter, SpreadSheet | benar |

## Template tmp (dengan Isian QA)

| Field | Nilai gold | Hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test basis / requirement / information #1 | BRD : | BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kartu Kredit | benar | BRD 2026 043 CONS CDD Pengembangan Instant Approva... /  |
| test basis / system design / information #1 | DSN : | CR261003_System Design | benar | CR261003_System Design /  |
| risk of testing > product risk /  / risk #1 | Hasil Pre-Screening SLIK tidak sesuai dengan rule bisnis (kolektibilitas, DPD, proxy incom... |  | terlewat |  |
| risk of testing > product risk /  / mitigation #1 | Melakukan SIT/UAT menggunakan seluruh kombinasi rule SLIK, boundary value. |  | memang tidak diisi |  |
| risk of testing > project risk /  / risk #1 | Environment SIT tidak dapat mensimulasikan Pre Screening SLIK |  | memang tidak diisi |  |
| risk of testing > project risk /  / mitigation #1 | Menggunakan Script Patching dari Dev |  | memang tidak diisi |  |
| items & test scope > feature / requirement /  / in scope #1 | Pre-Screening SLIK Bypass pengecekan SLIK di LOS Automasi pengecekan Dukcapil dan ASLI RI/... | - Pre-Screening SLIK - Bypass Pengecekan SLIK di LOS - Automasi Pengecekan Dukcapil dan AS... | benar | CR261003_Requirement Traceability Matrix (RTM) / 1. Requirement Traceability Matrix (RTM) |

## Template sit (dengan Isian QA)

| Field | Nilai gold | Hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process sit > test plan sit > test strategy sit / test data / information #1 | Data Nasabah | Data Nasabah, Data Whitelist EDM | benar | Isian QA /  |
| dynamic test process sit > test model specification sit > test model & traceability sit /  / test model #1 | Scenario based, Requirement based sesuai dengan 01-01. CCPIABKKA - Scenario Detail & Scree... |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #1 | Data Nasabah | Data Nasabah, Data Whitelist EDM | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #2 | Data Whitelist EDM | Data Nasabah, Data Whitelist EDM | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / responsibility #2 | Product Tester | Product Tester | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #2 | SIT UAT Deployment | SIT, UAT, Deployment | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan | Tidak Dibutuhkan | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / archiving or disposal #2 | Archieved | Archieved | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #1 | DBEaver | DBEaver, Postman, Chrome, SpreadSheet | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #2 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #3 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #4 | SpreadSheet | DBEaver, Postman, Chrome, SpreadSheet | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #4 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process sit > test execution log, result & incident report sit /  /  #6 | Ditemukan bug pada saat SIT |  | memang tidak diisi |  |

## Template uat (dengan Isian QA)

| Field | Nilai gold | Hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process uat > test plan uat > test strategy uat / test data / information #1 | Data Nasabah Data Whitelist EDM | Data Nasabah, Data Whitelist EDM | benar | Isian QA /  |
| dynamic test process uat > test model specification uat > test model & traceability uat /  / test model #1 | Scenario based, Requirement based sesuai dengan 02-02. CCPIABKKA Screen Capture UAT - QCM ... |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / test data requirement #1 | Data Nasabah | Data Nasabah, Data Whitelist EDM | benar | Isian QA /  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #1 | DBEaver | DBEaver, Postman, Chrome, SpreadSheet | benar | Isian QA /  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #2 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #3 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #4 | SpreadSheet | DBEaver, Postman, Chrome, SpreadSheet | benar | Isian QA /  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #4 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process uat > test execution log, result & incident report uat /  /  #6 | Ditemukan incident/ bug pada saat UAT |  | memang tidak diisi |  |

## Template dt (dengan Isian QA)

| Field | Nilai gold | Hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process dt > test plan dt > test strategy dt / test data / information #1 | Data Nasabah yang sudah melalui Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar | Isian QA /  |
| dynamic test process dt > test model specification dt > test model & traceability dt /  / test model #1 | Scenario based, Requirement based sesuai dengan 03-03. CCPIABKKA - Screen Capture Deployme... |  | memang tidak diisi |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / test data requirement #1 | Data Nasabah yang sudah melalui Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar | Isian QA /  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / responsibility #1 | CRM CDD | CRM CDD | benar | Isian QA /  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / period needed #1 | Deployment |  | memang tidak diisi |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / readiness status #1 | 35 Menunggu Engine Whitelist dari EDM Ready |  | memang tidak diisi |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #2 | Chrome | HeidiSQL, Chrome, Jmeter, SpreadSheet | benar | Isian QA /  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #3 | Jmeter |  | memang tidak diisi |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #4 | SpreadSheet |  | memang tidak diisi |  |
| dynamic test process dt > test execution log, result & incident report dt /  /  #6 | Ditemukan incident/ bug pada saat DT |  | memang tidak diisi |  |
