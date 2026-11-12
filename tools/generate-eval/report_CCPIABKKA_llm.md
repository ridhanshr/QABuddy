# Laporan evaluasi Generate dengan LLM (L3): CCPIABKKA

Embedding: embeddinggemma:latest. Model chat: gemma3:4b-it-qat (dari Settings). Template resmi TMP 1644049317, SIT 1644049321, UAT 1644049325, DT 1644049347. Sumber: hanya BRD dan Pengembang. Batas min_similarity 0.37. Halaman Screen Capture tidak diisi dan tidak dinilai (0 field dikeluarkan; halaman TMP/SIT/UAT/DT yang dinilai bukan halaman Screen Capture).

## Ringkasan skor: LLM mati vs nyala

| Mode | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| LLM mati | 446 | 20 | 0 | 0 | 1 | 23 | 0 | 0 | 20/21 = 95% |
| LLM nyala | 446 | 20 | 0 | 1 | 0 | 23 | 0 | 1 | 20/21 = 95% |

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
| Waktu LLM | 36 dtk |
| Waktu total run | 50 dtk |
| Nilai LLM tidak grounded / bukan Suggested | 0 |

## Field risiko (Product / Project Risk)

| Risiko, mode | Field | Benar | Salah sumber | Salah nilai | Terlewat | Memang tidak diisi | Terisi berlebih | Total salah isi | Recall |
|---|---|---|---|---|---|---|---|---|---|
| LLM mati | 2 | 0 | 0 | 0 | 1 | 1 | 0 | 0 | 0/1 = 0% |
| LLM nyala | 2 | 0 | 0 | 1 | 0 | 1 | 0 | 1 | 0/1 = 0% |

Panggilan LLM risiko:

- CCPIABKKA tmp Risk *: 5 rows -> 1 risiko, 0 tidak grounded
- CCPIABKKA tmp Risk *: 0 rows -> Missing

### Draft risiko di samping gold

Kemiripan makna = cosine terbaik antara gold dan satu risiko draft (embeddinggemma, task sentence similarity). Patokan baca: >= 0,80 makna sama, 0,65-0,80 mirip, < 0,65 beda. Nilai di tabel skor tetap dari penilai kata; kemiripan makna hanya informasi.

| Field | Baris sumber | Draft LLM | Gold | Nilai (kata) | Kemiripan makna |
|---|---|---|---|---|---|
| risk of testing > product risk /  / risk #1 | 3 / Pre-Screening SLIK As a CDD/CRO Group I want … melakukan pre-washed SLIK terhadap nasabah yang telah lolos credit sc... | - Kriteria filter pre-washed SLIK yang dinamis dan terparameter dapat menghasilkan hasil yang tidak konsisten atau salah jika parameter tidak dikonfigurasi dengan benar. | Hasil Pre-Screening SLIK tidak sesuai dengan rule bisnis (kolektibilitas, DPD, proxy income) sehingga nasabah yang tidak... | salah nilai | 0,72 |
| risk of testing > project risk /  / risk #1 |  |  | Environment SIT tidak dapat mensimulasikan Pre Screening SLIK | memang tidak diisi | - |

## Contoh field (sumber, ekstraksi, LLM, gold)

| Field | Teks sumber | Nilai ekstraksi | Nilai LLM | Nilai gold | Hasil LLM |
|---|---|---|---|---|---|
| risk of testing > product risk /  / risk #1 | 3 / Pre-Screening SLIK As a CDD/CRO Group I want … melakukan pre-washed SLIK terhadap nasa... |  | - Kriteria filter pre-washed SLIK yang dinamis dan terparameter dapat menghasilkan hasil y... | Hasil Pre-Screening SLIK tidak sesuai dengan rule bisnis (kolektibilitas, DPD, proxy incom... | suggested |
| risk of testing > project risk /  / risk #1 |  |  | - | Environment SIT tidak dapat mensimulasikan Pre Screening SLIK | not found |

## Template tmp (LLM nyala)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | LLM | Sumber |
|---|---|---|---|---|---|
| test basis / requirement / information #1 | BRD : | BRD 2026 043 CONS CDD Pengembangan Instant Approval BRI Kartu Kredit | benar | - | BRD 2026 043 CONS CDD Pengembangan Instant Approva... /  |
| test basis / system design / information #1 | DSN : | CR261003_System Design | benar | - | CR261003_System Design /  |
| risk of testing > product risk /  / risk #1 | Hasil Pre-Screening SLIK tidak sesuai dengan rule bisnis (kolektibilitas, DPD, proxy incom... | - Kriteria filter pre-washed SLIK yang dinamis dan terparameter dapat menghasilkan hasil y... | salah nilai | suggested | BRD 2026 043 CONS CDD Pengembangan Instant Approva... / 2. Kebutuhan Fungsional > A. Pengembangan Automasi Pre-Washed Whitelisted |
| risk of testing > product risk /  / mitigation #1 | Melakukan SIT/UAT menggunakan seluruh kombinasi rule SLIK, boundary value. |  | memang tidak diisi | - |  |
| risk of testing > project risk /  / risk #1 | Environment SIT tidak dapat mensimulasikan Pre Screening SLIK |  | memang tidak diisi | not found |  |
| risk of testing > project risk /  / mitigation #1 | Menggunakan Script Patching dari Dev |  | memang tidak diisi | - |  |
| items & test scope > feature / requirement /  / in scope #1 | Pre-Screening SLIK Bypass pengecekan SLIK di LOS Automasi pengecekan Dukcapil dan ASLI RI/... | - Pre-Screening SLIK - Bypass Pengecekan SLIK di LOS - Automasi Pengecekan Dukcapil dan AS... | benar | - | CR261003_Requirement Traceability Matrix (RTM) / 1. Requirement Traceability Matrix (RTM) |

## Template sit (LLM nyala)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | LLM | Sumber |
|---|---|---|---|---|---|
| test management process sit > test plan sit > test strategy sit / test data / information #1 | Data Nasabah | Data Nasabah, Data Whitelist EDM | benar | - | Isian QA /  |
| dynamic test process sit > test model specification sit > test model & traceability sit /  / test model #1 | Scenario based, Requirement based sesuai dengan 01-01. CCPIABKKA - Scenario Detail & Scree... |  | memang tidak diisi | - |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #1 | Data Nasabah | Data Nasabah, Data Whitelist EDM | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi | - |  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / test data requirement #2 | Data Whitelist EDM | Data Nasabah, Data Whitelist EDM | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / responsibility #2 | Product Tester | Product Tester | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / period needed #2 | SIT UAT Deployment | SIT, UAT, Deployment | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / resetting needs #2 | Tidak Dibutuhkan | Tidak Dibutuhkan | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test data requirement & readiness sit /  / archiving or disposal #2 | Archieved | Archieved | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #1 | DBEaver | DBEaver, Postman, Chrome, SpreadSheet | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi | - |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #2 | SIT UAT Deployment |  | memang tidak diisi | - |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #3 | SIT UAT Deployment |  | memang tidak diisi | - |  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / hardware software #4 | SpreadSheet | DBEaver, Postman, Chrome, SpreadSheet | benar | - | Isian QA /  |
| dynamic test process sit > test data & environment sit > test environment requirement and readiness sit /  / period needed #4 | SIT UAT Deployment |  | memang tidak diisi | - |  |
| dynamic test process sit > test execution log, result & incident report sit /  /  #6 | Ditemukan bug pada saat SIT |  | memang tidak diisi | - |  |

## Template uat (LLM nyala)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | LLM | Sumber |
|---|---|---|---|---|---|
| test management process uat > test plan uat > test strategy uat / test data / information #1 | Data Nasabah Data Whitelist EDM | Data Nasabah, Data Whitelist EDM | benar | - | Isian QA /  |
| dynamic test process uat > test model specification uat > test model & traceability uat /  / test model #1 | Scenario based, Requirement based sesuai dengan 02-02. CCPIABKKA Screen Capture UAT - QCM ... |  | memang tidak diisi | - |  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / test data requirement #1 | Data Nasabah | Data Nasabah, Data Whitelist EDM | benar | - | Isian QA /  |
| dynamic test process uat > test data & environment uat > test data requirement & readiness uat /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi | - |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #1 | DBEaver | DBEaver, Postman, Chrome, SpreadSheet | benar | - | Isian QA /  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #1 | SIT UAT Deployment |  | memang tidak diisi | - |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #2 | SIT UAT Deployment |  | memang tidak diisi | - |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #3 | SIT UAT Deployment |  | memang tidak diisi | - |  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / hardware software #4 | SpreadSheet | DBEaver, Postman, Chrome, SpreadSheet | benar | - | Isian QA /  |
| dynamic test process uat > test data & environment uat > test environment requirement and readiness uat /  / period needed #4 | SIT UAT Deployment |  | memang tidak diisi | - |  |
| dynamic test process uat > test execution log, result & incident report uat /  /  #6 | Ditemukan incident/ bug pada saat UAT |  | memang tidak diisi | - |  |

## Template dt (LLM nyala)

Field yang tidak berubah dari template tidak ditampilkan.

| Field | Nilai gold | Hasil Generate | Nilai | LLM | Sumber |
|---|---|---|---|---|---|
| test management process dt > test plan dt > test strategy dt / test data / information #1 | Data Nasabah yang sudah melalui Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar | - | Isian QA /  |
| dynamic test process dt > test model specification dt > test model & traceability dt /  / test model #1 | Scenario based, Requirement based sesuai dengan 03-03. CCPIABKKA - Screen Capture Deployme... |  | memang tidak diisi | - |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / test data requirement #1 | Data Nasabah yang sudah melalui Whitelist EDM | Data Nasabah yang sudah melalui Whitelist EDM | benar | - | Isian QA /  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / responsibility #1 | CRM CDD | CRM CDD | benar | - | Isian QA /  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / period needed #1 | Deployment |  | memang tidak diisi | - |  |
| dynamic test process dt > test data & environment dt > test data requirement & readiness dt /  / readiness status #1 | 35 Menunggu Engine Whitelist dari EDM Ready |  | memang tidak diisi | - |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #2 | Chrome | HeidiSQL, Chrome, Jmeter, SpreadSheet | benar | - | Isian QA /  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #3 | Jmeter |  | memang tidak diisi | - |  |
| dynamic test process dt > test data & environment dt > test environment requirement and readiness dt /  / hardware software #4 | SpreadSheet |  | memang tidak diisi | - |  |
| dynamic test process dt > test execution log, result & incident report dt /  /  #6 | Ditemukan incident/ bug pada saat DT |  | memang tidak diisi | - |  |
