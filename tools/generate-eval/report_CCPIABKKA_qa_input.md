# Laporan Isian QA: CCPIABKKA

Embedding embeddinggemma:latest, batas min_similarity 0.37. Isian QA disimulasikan dari dokumen QA yang benar (fixture `tests/fixtures/gold/ccpiabkka/qa_inputs.json`). Field PIC, DAST dan Pentest diisi manual oleh user dan tidak dinilai. Halaman Screen Capture tidak diisi dan tidak dinilai.

## Skor: tanpa vs dengan Isian QA

| Run | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| asli, tanpa Isian QA | 446 | 1 | 0 | 0 | 10 | 31 | 3 | 3 | 1/11 = 9% |
| asli, dengan Isian QA | 446 | 12 | 0 | 0 | 2 | 28 | 3 | 3 | 12/14 = 86% |
| tiruan, dengan Isian QA | 446 | 12 | 0 | 0 | 2 | 28 | 2 | 2 | 12/14 = 86% |

Recall = benar / (benar + salah sumber + salah nilai + terlewat). Nilai dari Isian QA berstatus Suggested: user tetap memilih Accept/Edit/Keep/Reject.

## Field yang diisi dari Isian QA

| Template | Field | Nilai gold | Nilai Generate | Nilai |
|---|---|---|---|---|
| sit | test management process sit > test plan sit > test strategy sit / test data / information #1 | Data Nasabah | Data Nasabah yang sudah melalui Whitelist EDM | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #1 | Data Nasabah | Data Nasabah yang sudah melalui Whitelist EDM | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #2 | Data Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / responsibility #2 | Product Tester | CRM CDD, Product Tester | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #2 | SIT UAT Deployment | SIT, UAT, Deployment | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan | Tidak Dibutuhkan | benar |
| sit | dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / archiving or disposal #2 | Archieved | Archieved | benar |
| uat | test management process uat > test plan uat > test strategy uat / test data / information #1 | Data Nasabah Data Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar |
| uat | dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / test data requirement #1 | Data Nasabah | Data Nasabah yang sudah melalui Whitelist EDM | benar |
| dt | test management process dt > test plan dt > test strategy dt / test data / information #1 | Data Nasabah yang sudah melalui Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar |
| dt | dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / test data requirement #1 | Data Nasabah yang sudah melalui Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar |

## Template tmp (dengan Isian QA)

| Field | Nilai gold | Hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test basis / requirement / information #1 | BRD : | - BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kartu Kredit (versi 1) | terisi berlebih | BRD 2026 043 CONS CDD Pengembangan Instant Approva... / 2. Kebutuhan Fungsional > C. Pengembangan Sistem Aplikasi Back End & Surrounding (LOS, Middleware, dll) > 2.1.4 Laporan yang Diharapkan |
| test basis / system design / information #1 | DSN : | - CR261003_Functional Requirement Design - #1 Enchancement API OA (versi 1) - CR261003_Fun... | terisi berlebih | CR261003_Functional Requirement Design - #1 Enchan... /  |
| risk of testing > product risk /  / risk #1 | Hasil Pre-Screening SLIK tidak sesuai dengan rule bisnis (kolektibilitas, DPD, proxy incom... |  | terlewat |  |
| risk of testing > product risk /  / mitigation #1 | Melakukan SIT/UAT menggunakan seluruh kombinasi rule SLIK, boundary value. |  | memang tidak diisi |  |
| risk of testing > project risk /  / risk #1 | Environment SIT tidak dapat mensimulasikan Pre Screening SLIK |  | memang tidak diisi |  |
| risk of testing > project risk /  / mitigation #1 | Menggunakan Script Patching dari Dev |  | memang tidak diisi |  |
| items & test scope > feature / requirement /  / in scope #1 | Pre-Screening SLIK Bypass pengecekan SLIK di LOS Automasi pengecekan Dukcapil dan ASLI RI/... | - Pre-Screening SLIK - Bypass Pengecekan SLIK di LOS - Automasi Pengecekan Dukcapil dan AS... | benar | CR261003_Requirement Traceability Matrix (RTM) / 1. Requirement Traceability Matrix (RTM) |

## Template sit (dengan Isian QA)

| Field | Nilai gold | Hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process sit > test plan sit > test strategy sit / test data / information #1 | Data Nasabah | Data Nasabah yang sudah melalui Whitelist EDM | benar | Isian QA /  |
| dynamic test process sit > test model specification sit > test model & traceability sit /  / test model #1 | Scenario based, Requirement based sesuai dengan 01-01. CCPIABKKA - Scenario Detail & Scree... |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #1 | Data Nasabah | Data Nasabah yang sudah melalui Whitelist EDM | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #2 | Data Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / responsibility #2 | Product Tester | CRM CDD, Product Tester | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #2 | SIT UAT Deployment | SIT, UAT, Deployment | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan | Tidak Dibutuhkan | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / archiving or disposal #2 | Archieved | Archieved | benar | Isian QA /  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #1 | DBEaver |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #2 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #3 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #4 | SpreadSheet |  | memang tidak diisi |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #4 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process sit > test execution log, result & incident report sit /  /  #6 | Ditemukan bug pada saat SIT |  | memang tidak diisi |  |

## Template uat (dengan Isian QA)

| Field | Nilai gold | Hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process uat > test plan uat > test strategy uat / test data / information #1 | Data Nasabah Data Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar | Isian QA /  |
| dynamic test process uat > test model specification uat > test model & traceability uat /  / test model #1 | Scenario based, Requirement based sesuai dengan 02-02. CCPIABKKA Screen Capture UAT - QCM ... |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / test data requirement #1 | Data Nasabah | Data Nasabah yang sudah melalui Whitelist EDM | benar | Isian QA /  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #1 | DBEaver |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #2 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #3 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #4 | SpreadSheet |  | memang tidak diisi |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #4 | SIT UAT Deployment |  | memang tidak diisi |  |
| dynamic test process uat > test execution log, result & incident report uat /  /  #6 | Ditemukan incident/ bug pada saat UAT |  | memang tidak diisi |  |

## Template dt (dengan Isian QA)

| Field | Nilai gold | Hasil Generate | Nilai | Sumber |
|---|---|---|---|---|
| test management process dt > test plan dt > test strategy dt / exit criteria test completion criteria / information #1 | Pengembangan berjalan sesuai dengan kebutuhan user Tidak ada temuan pada saat test di laku... | "terjadwal Agar Melalui perimeter security yang memadai Agar Business continuity plan ters... | terisi berlebih | CR261003_Non-Functional Requirement Design - Penge... / 1. Design Non Functional Requirement > Application Design Review Form |
| test management process dt > test plan dt > test strategy dt / test data / information #1 | Data Nasabah yang sudah melalui Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar | Isian QA /  |
| dynamic test process dt > test model specification dt > test model & traceability dt /  / test model #1 | Scenario based, Requirement based sesuai dengan 03-03. CCPIABKKA - Screen Capture Deployme... |  | memang tidak diisi |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / test data requirement #1 | Data Nasabah yang sudah melalui Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar | Isian QA /  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / responsibility #1 | CRM CDD |  | terlewat |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / period needed #1 | Deployment |  | memang tidak diisi |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / readiness status #1 | 35 Menunggu Engine Whitelist dari EDM Ready |  | memang tidak diisi |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #2 | Chrome |  | memang tidak diisi |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #3 | Jmeter |  | memang tidak diisi |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #4 | SpreadSheet |  | memang tidak diisi |  |
| dynamic test process dt > test execution log, result & incident report dt /  /  #6 | Ditemukan incident/ bug pada saat DT |  | memang tidak diisi |  |


## Bagian C: draft risiko oleh LLM (gemma3:4b-it-qat), dengan Isian QA terisi

Draft risiko berstatus Suggested (origin LLM), lolos cek grounding, dan mengutip baris sumber. 'Salah nilai' di sini berarti risiko yang diusulkan berbeda dari risiko yang dipilih QA di dokumen gold.

### Ringkasan skor: LLM mati vs nyala

| Mode | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| LLM mati | 446 | 12 | 0 | 0 | 2 | 28 | 3 | 3 | 12/14 = 86% |
| LLM nyala | 446 | 12 | 0 | 1 | 1 | 28 | 3 | 4 | 12/14 = 86% |

Recall = benar / (benar + salah sumber + salah nilai + terlewat).

### Langkah LLM

| Ukuran | Nilai |
|---|---|
| Field kandidat (dikirim ke LLM) | 3 |
| Diterima (origin LLM, Suggested) | 1 |
| Ditolak (grounding / format / hanya ulang nama field) | 1 |
| Tidak ditemukan di sumber | 1 |
| Timeout (120 dtk) | 0 |
| Dilewati (LLM berhenti setelah gagal) | 0 |
| Waktu LLM | 117 dtk |
| Waktu total run | 143 dtk |
| Nilai LLM tidak grounded / bukan Suggested | 0 |

### Field risiko (Product / Project Risk)

| Risiko, mode | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| LLM mati | 2 | 0 | 0 | 0 | 1 | 1 | 0 | 0 | 0/1 = 0% |
| LLM nyala | 2 | 0 | 0 | 1 | 0 | 1 | 0 | 1 | 0/1 = 0% |

Panggilan LLM risiko:

- CCPIABKKA tmp Risk *: 5 rows -> 5 risiko, 0 tidak grounded
- CCPIABKKA tmp Risk *: 0 rows -> Missing

### Contoh risiko (sumber, draft LLM, gold)

| Field | Baris sumber | Draft LLM | Gold | Nilai |
|---|---|---|---|---|
| risk of testing > product risk /  / risk #1 | 5 / Product Recommendation As a CDD Group I want … menetapkan product recommendation bagi nasabah yang telah memperoleh ... | - Parameter konfigurasi decision threshold yang tidak sesuai dapat menyebabkan aplikasi disetujui secara otomatis untuk risiko yang seharusnya ditolak, meningka... | Hasil Pre-Screening SLIK tidak sesuai dengan rule bisnis (kolektibilitas, DPD, proxy income) sehingg... | salah nilai |
| risk of testing > project risk /  / risk #1 |  |  | Environment SIT tidak dapat mensimulasikan Pre Screening SLIK | memang tidak diisi |
