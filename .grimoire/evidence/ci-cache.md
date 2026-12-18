# CI Build & Cache Optimization Evidence

**Plan:** `.grimoire/plans/20261218-05-ci-cache.md`
**Branch:** `ci/optimize-build-cache`
**Baseline Runner (observed in Actions):** `ubuntu-latest` -> `ubuntu-26.04` (Ubuntu 26.04.1 LTS, Linux x64)

---

## T1. Baseline dan Kontrak CI

### 1. Kontrak Workflow (`baseline-parity`)

Diperiksa langsung pada `.github/workflows/ci.yml`, `.github/workflows/release.yml`, dan `Dockerfile`:

| Skenario Event | Job yang Berjalan | Verifikasi Run / Kontrak |
|---|---|---|
| `pull_request` | `rust`, `supply-chain`, `frontend`, `e2e`, `docker-smoke` (5 job paralel) | Terkonfirmasi di run `50308082272`, `50303138793`, `50221529873`, `50220045355`, `50218610966`, `50206088358` |
| `push` ke `development` | Hanya `rust` dan `frontend` (`supply-chain`, `e2e`, `docker-smoke` `skipped`) | Terkonfirmasi di run `50308934078`, `50304696470`, `50221492335` (pasca-`C1` `7652ac7`) |
| `push` ke `main` (via `release.yml` job `gate`) | `gate` memanggil `ci.yml` (`github.event_name == 'push'`, `github.ref == 'refs/heads/main'`) -> seluruh 5 job CI jalan, dilanjutkan `version` -> `image` -> `release` | Terkonfirmasi di run `50225551052` |
| `schedule` (`0 2 * * *`) | Hanya `supply-chain` (`rust`, `frontend`, `e2e`, `docker-smoke` memakai `if: github.event_name != 'schedule'`) | `gh run list --workflow ci.yml --event schedule` mengembalikan `[]` (0 sampel historis); kontrak diverifikasi dari kondisi `if:` di `.github/workflows/ci.yml` |

### 2. Pengukuran Baseline `pull_request` (Pasca-`C1`, n = 6 run sukses)

Run gagal (`50305933920`, `50300504568`, `50216673827`, `50216612180`, `49734195323`) tidak dimasukkan ke hitungan warm. Semua waktu berasal dari `gh run view <id> --json jobs` dan timestamp log GitHub Actions (`createdAt`..`updatedAt` untuk wall-clock PR; `startedAt`..`completedAt` per job termasuk `Set up job` dan `Post ...`).

| Run ID | SHA (`headSha`) | Kategori Perubahan | Wall PR (s) | `rust` (s) | `supply-chain` (s) | `frontend` (s) | `e2e` (s) | `docker-smoke` (s) | Total Runner (s / m) |
|---|---|---|---|---|---|---|---|---|---|
| `50308082272` | `50e6bab` | Warm, Rust/FE source berubah | 263 | 118 | 27 | 37 | 255 | 227 | 664s (11.07m) |
| `50303138793` | `3bb5502` | Warm, FE/test/Rust berubah | 266 | 104 | 19 | 33 | 246 | 243 | 645s (10.75m) |
| `50221529873` | `93a724d` | Warm, Rust/CI berubah (PR dev->main) | 243 | 105 | 18 | 29 | 220 | 236 | 608s (10.13m) |
| `50220045355` | `7652ac7` | Warm, CI-only (`.github/workflows/ci.yml`) | 217 | 107 | 17 | 31 | 210 | 102 | 467s (7.78m) |
| `50218610966` | `3ef6221` | Warm, Rust source berubah | 320 | 136 | 23 | 31 | 205 | 299 | 694s (11.57m) |
| `50206088358` | `bda0b4e` | Warm, Docs-only (`docs/*.md`) | 247 | 134 | 17 | 36 | 244 | 97 | 528s (8.80m) |
| **Median (n = 6)** | — | **Semua PR sukses** | **255.0s** | **112.5s** | **18.5s** | **32.0s** | **232.0s** | **231.5s** | **626.5s (10.44m)** |

Pemisahan skenario `docker-smoke` berdasarkan jenis perubahan:
- **Perubahan source Rust (`n = 4`: `50308082272`, `50303138793`, `50221529873`, `50218610966`):** `Build the image` = `134s`, `143s`, `142s`, `145s` (median `142.5s`; step `cargo build --release --locked -p server --bins` mengompilasi ulang seluruh ~200+ crate dari nol selama `112s–115s`); total job `docker-smoke` = `227s`, `243s`, `236s`, `299s` (median **`239.5s`**).
- **Perubahan non-source / docs-only / CI-only (`n = 2`, sampel < 3 dilaporkan terpisah: `50220045355`, `50206088358`):** `Build the image` = `4s`, `4s` (`CACHED` penuh); total job `docker-smoke` = `102s`, `97s` (median `99.5s`).

### 3. Pengukuran Event Lain (Sampel Terpisah)

#### a. `push` ke `development` (Pasca-`C1`, n = 3 run sukses)

| Run ID | SHA | `rust` (s) | `frontend` (s) | `supply-chain` / `e2e` / `docker-smoke` | Wall (s) | Total Runner (s / m) |
|---|---|---|---|---|---|---|
| `50308934078` | `11263ed` | 139 | 38 | skipped | 146 | 177s (2.95m) |
| `50304696470` | `b21b317` | 131 | 36 | skipped | 139 | 164s (2.73m) |
| `50221492335` | `93a724d` | 82 | 40 | skipped | 88 | 122s (2.03m) |
| **Median (n = 3)** | — | **131.0s** | **38.0s** | — | **139.0s** | **164.0s (2.73m)** |

#### b. `push` ke `main` — `Release` workflow (Pasca-`C1`, n = 1 — sampel < 3)

Run `50225551052` (`9a709e6`, wall `420s`, total runner `832s` / `13.87m`):
- `gate / supply-chain`: `20s`, `gate / frontend`: `34s`, `gate / rust`: `141s`, `gate / docker-smoke`: `260s` (`Build the image` `163s`, `docker-smoke.sh` `78s`), `gate / e2e`: `267s` (`make test-e2e` `146s`, `cargo build` `35s + 35s`).
- `version`: `6s`; `image`: `33s` (`docker/build-push-action` `14s`, memakai layer cache `routrix-image` dari `gate / docker-smoke`); `release`: `71s` (`cargo build --release --locked -p server --bins` `25s`, `npm run build` `10s`).

#### c. Sampel Cold (Pra-`C1`, sampel < 3 — dilaporkan terpisah)

Run warm tidak memperlihatkan biaya kompilasi awal karena cache `Swatinem/rust-cache@v2` telah terisi; sampel cold historis:
- **`supply-chain` cold (`49734195323`, `bfdeda4a`, n = 1 — job `supply-chain` sukses meski job `e2e` gagal):** `Swatinem/rust-cache@v2` miss (restore `1s`, save `4s`); `cargo install --locked cargo-deny` membutuhkan **`173s`** (total job `196s`). Pada run warm, `cargo-deny v0.22.3` terpasang dari cache (`0s–1s`).
- **`e2e` cold (`49739176834` `34ca77d` & `49736795715` `157fbc7`, n = 2):** `Swatinem/rust-cache@v2` miss (restore `1s`, save `5s`); `cargo build --release --locked --features server/e2e-fixture` = `179s` / `194s`; `cargo build --release --locked --bin server --bin provision_test_auth` = `50s` / `54s`; total job `e2e` = `443s` / `474s`.

### 4. Ringkasan Cache Hit & Durasi per Step (Baseline Run `50308082272`, `50221529873`, `50220045355`)

| Job | Step Cache / Install | Status Cache | Durasi Restore / Save | Durasi Step Kerja |
|---|---|---|---|---|
| `rust` | `Swatinem/rust-cache@v2` (`v0-rust-rust-Linux-x64-dc146b96-0987a1a9`) | Hit | Restore `3s–9s` / Save `0s` | `cargo test` default `41s–59s`, `e2e-fixture` `40s–58s` |
| `supply-chain` | `Swatinem/rust-cache@v2` (`v0-rust-supply-chain-Linux-x64-0c0b627b-0987a1a9`) | Hit (`49734195323` miss: `173s`) | Restore `1s–3s` / Save `0s` (cold save `4s`) | `cargo install cargo-deny` `0s–1s` (cold `173s`), `cargo deny check` `1s–3s` (`cargo-deny 0.22.3`) |
| `supply-chain` | `actions/setup-node@v4` (`node-cache-Linux-x64-npm-9ffec43f...`) | Hit | Restore integrated `4s–6s` / Post `0s` | `npm ci` `2s–4s`, `npm audit` `0s–1s` |
| `frontend` | `actions/setup-node@v4` (`node-cache-Linux-x64-npm-9ffec43f...`) | Hit | Restore integrated `4s–7s` / Post `0s` | `npm ci` `2s–3s`, `check` `6s–9s`, `test:unit` `0s–1s`, `build` `10s–14s` |
| `e2e` | `Swatinem/rust-cache@v2` (`v0-rust-e2e-Linux-x64-dc146b96-0987a1a9`, ~136 MB) | Hit (dependency crates; workspace `server` selalu compile ulang) | Restore `1s–8s` / Save `0s` (cold save `5s`) | `cargo fetch` `0s–1s`; `cargo build` x2 = `22s–35s` + `23s–35s` (cold `179s+50s` / `194s+54s`) |
| `e2e` | `actions/setup-node@v4` (`node-cache-Linux-x64-npm-...`, ~44 MB) | Hit | Restore integrated `3s–8s` / Post `0s` | `npm ci` `2s–3s` |
| `e2e` | `npx playwright install --with-deps chromium` (tanpa cache; ~327 MiB Chromium+FFmpeg+Headless Shell) | N/A | — | `17s–33s` (Run `50308082272`: apt-get ~8s, download ~8s, total `18s`) |
| `e2e` | `make test-e2e` | N/A | — | `120s–146s` (termasuk `build-web` ~14s + rebuild `vite` oleh `playwright.config.ts` ~15s + 3 suite Playwright; `[WebServer]` cargo no-op `0.06s–0.09s`) |
| `docker-smoke` | `docker/build-push-action@v6` (`type=gha,scope=routrix-image,mode=max`) | Layer `web` & `COPY Cargo.*`: Hit; `cargo build` di `server`: Miss saat `apps/server` berubah | Import/Export integrated (`Post` `1s–2s`) | `Build the image`: `134s–145s` saat source berubah (`cargo build` `112s–115s`), `4s` saat source tidak berubah; `docker-smoke.sh`: `77s–132s` |

### 5. Temuan Awal Bottleneck untuk Phase 1 & 2
1. **Critical path PR (wall time `217s–320s`, median `255.0s`):** dikendalikan oleh **`e2e` (`205s–255s`, median `232.0s`)** dan **`docker-smoke` (`227s–299s`, median `239.5s` saat source Rust berubah)**.
2. **`docker-smoke` tidak mengekspor cache dependency Rust:** `--mount=type=cache,target=/src/target` tidak diekspor ke cache `type=gha` sehingga setiap perubahan file di `apps/server/` mengompilasi ulang seluruh crate dependency (~112s–115s).
3. **`supply-chain` cold penalty (`173s`):** `cargo install --locked cargo-deny` mengompilasi dari source saat cache miss/invalidasi.
4. **Chromium di `e2e` (`17s–33s`):** ~8s untuk `apt-get`, ~8–25s unduh ~327 MiB; butuh pengukuran nyata GHA sebelum memutuskan apakah cache GHA menghemat >=5% dibanding CDN Azure.
5. **Rust di `e2e`:** `Swatinem/rust-cache@v2` sudah cache hit penuh pada dependency, tetapi mengompilasi ulang crate workspace `server` dua kali (`22s–35s` + `23s–35s`) untuk varian `e2e-fixture` dan production.

---

## T2. Percepat Instalasi Tool Audit dan Dependency npm

### Perubahan
- **`.github/workflows/ci.yml` (`supply-chain`):**
  - Mengganti `cargo install --locked cargo-deny` dengan `taiki-e/install-action@501bf3595e5fdb7b77ce4ef5d2296dfecfe6602c` (`v2.91.3`, `tool: cargo-deny@0.22.3`). Versi `0.22.3` sama dengan baseline yang terpasang di CI dan menggunakan manifest SHA256 bawaan `install-action` (`f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c` untuk `x86_64-unknown-linux-musl`).
  - Menghapus `Swatinem/rust-cache@v2` dari job `supply-chain` karena tidak ada lagi kompilasi crate atau `cargo install`, sambil mempertahankan `dtolnay/rust-toolchain@stable` (`cargo` untuk `cargo metadata` oleh `cargo-deny`), `cargo deny check`, `npm ci`, dan `npm audit --omit=dev --audit-level=high`.
- **`.github/workflows/ci.yml` (`frontend` dan `e2e`):**
  - Mengubah `npm ci` menjadi `npm ci --prefer-offline --no-audit` dengan tetap memakai `actions/setup-node@v4` (`cache: npm`, `cache-dependency-path: frontend/web/package-lock.json`).

### Verifikasi Lokal (`install-parity`)
| Pemeriksaan | Hasil | Catatan |
|---|---|---|
| Validasi YAML `.github/workflows/ci.yml` (`python3` `yaml.safe_load`) | Lulus (`YAML_OK`) | Dijalankan ulang setelah suntingan komentar terakhir |
| `actionlint` | Tidak dijalankan | `actionlint` tidak terpasang di lingkungan lokal (`actionlint not found`) |
| `cargo deny --version` | `cargo-deny 0.20.2` | CLI lokal terpasang (`0.22.3` dipin untuk runner CI via `install-action`) |
| `cargo deny check` (`BypassSandbox: true` untuk lock `~/.cargo/advisory-dbs/db.lock`) | Lulus (`advisories ok, bans ok, licenses ok, sources ok`) | Sesuai output baseline CI |
| `npm ci --prefer-offline --no-audit` (`frontend/web`) | Lulus (`added 86 packages in 7s`) | Lockfile sinkron |
| `npm run check` (`frontend/web`) | Lulus (`0 errors and 0 warnings`) | — |
| `npm run test:unit` (`frontend/web`) | Lulus (`78/78` di `23` suite) | — |
| `npm run build` (`frontend/web`) | Lulus (`✓ built in 3.72s`, 12 CSP hashes) | — |
| `npm audit --omit=dev --audit-level=high` (`BypassSandbox: true` untuk registry) | Lulus (`found 0 vulnerabilities`) | Audit eksplisit tetap aktif |
| Pengukuran sesudah di GHA (`3` sampel Linux) | **Belum terukur** | Branch belum di-push ke GitHub (agent tidak melakukan push) |

---

## T4. Pisahkan Layer Dependency Rust dari Source Aplikasi (`Dockerfile`)

### Perubahan
- **`Dockerfile` (`Stage 2`):**
  - Menambahkan stage `chef` (`FROM rust:1-slim-bookworm AS chef`, `WORKDIR /src`) yang mengunduh `cargo-chef` versi terkunci `v0.1.78` dari rilis resmi `LukeMathWalker/cargo-chef` berdasarkan `TARGETARCH` (`amd64` -> `x86_64-unknown-linux-musl` sha256 `aca691abfbfbbe00d482e0ed2249eec3091b65e96a0ce92947fb5b254d48b16d`; `arm64` -> `aarch64-unknown-linux-musl` sha256 `cd59b90fce5fa84c4189648fec33404ec5491791eebdb812df5e7fca8336408d`), memverifikasi checksum via `sha256sum -c -` (fail-closed untuk arsitektur tak didukung atau checksum mismatch), memasang ke `/usr/local/cargo/bin/cargo-chef`, dan memverifikasi `cargo chef --version`.
  - Menambahkan stage `planner` (`FROM chef AS planner`) yang menyalin `Cargo.toml`, `Cargo.lock`, dan `apps/server` lalu menjalankan `cargo chef prepare --recipe-path recipe.json`.
  - Memisahkan kompilasi dependency pada stage `server` (`FROM chef AS server`): menyalin `/src/recipe.json` dan menjalankan `cargo chef cook --release --locked -p server --bins --recipe-path recipe.json` **tanpa** `--mount=type=cache,target=/src/target` agar `/src/target` tersimpan pada layer normal image dan ikut diekspor oleh `cache-to: type=gha,scope=routrix-image,mode=max`.
  - Menyalin `Cargo.toml`, `Cargo.lock`, dan `apps/server` setelah `cook`, lalu menjalankan `cargo build --release --locked -p server --bins` dan menyalin serta men-strip ketiga binary (`server`, `provision_test_auth`, `reset_password`) ke `/out/` + membuat `/out/data`.
  - Stage 1 (`web`) dan Stage 3 (`gcr.io/distroless/cc-debian12:nonroot`, `/app/` binaries, `/app/web`, `--chown=65532:65532 --chmod=700 /out/data /data`, `ENV`, `EXPOSE 20127`, `VOLUME ["/data"]`, `ENTRYPOINT`, `CMD`) dipertahankan identik.

### Verifikasi Lokal (`docker-invalidation`)
| Pemeriksaan | Hasil | Catatan |
|---|---|---|
| Pemeriksaan source workspace (`apps/server/src/bin/`, `Cargo.lock`) | Lulus | 3 binary (`server`, `provision_test_auth`, `reset_password`); seluruh crate di `Cargo.lock` berasal dari `crates.io-index` |
| Validasi sintaks shell `RUN` block `chef` (`sh -n`) | Lulus (`exit 0`) | Diuji pada skrip instalasi `cargo-chef` `v0.1.78` |
| `docker info` (`BypassSandbox: true`) | Gagal (`daemon` tidak berjalan) | `/Users/gilangbudi/.orbstack/run/docker.sock` tidak ada (`orbctl status`: `Stopped`) |
| `docker buildx build --progress=plain --load -t routrix:smoke .` (lintas builder) | **Belum dijalankan** | Daemon Docker/OrbStack lokal berhenti; perlu dijalankan saat daemon aktif atau lewat GHA |
| `scripts/ci/docker-smoke.sh routrix:smoke` & konfirmasi GHA | **Belum dijalankan** | `docker-smoke.sh` mensyaratkan `GITHUB_ACTIONS`; branch belum di-push |

---

## T3. Keputusan Cache Chromium (`browser-cache`)

### Analisis Baseline vs Cache `~/.cache/ms-playwright`
- **Biaya baseline di GHA (`ubuntu-26.04`, 6 PR run pasca-`C1`):**
  - `npx playwright install --with-deps chromium`: `[18s, 31s, 24s, 17s, 18s, 33s]` (median **`21.0s`** dari median job `e2e` **`232.0s`**).
  - Rincian pada Run `50308082272` (`18s` total):
    - Instalasi dependensi OS via `apt-get` (`libasound2t64`, `libatk*`, `libnss3`, `fonts-*`, dll.): **~8s** (tidak dapat dicache lewat `~/.cache/ms-playwright`; tetap harus berjalan tiap run).
    - Unduh `Chrome for Testing 159.0.8154.6` (`199.3 MiB`) + `FFmpeg` (`2.2 MiB`) + `Chrome Headless Shell` (`125.7 MiB`) = **`327.2 MiB`** dari `cdn.playwright.dev`: **~8s**.
- **Evaluasi ambang (perbaik `>= 5%` pada median job warm = `>= 11.6s` tanpa memburukkan cold `> 5%`):**
  - Cache restore/decompress arsip `~327+ MiB` lewat `actions/cache` (`actions/cache@55cc8345863c7cc4c66a329aec7e433d2d1c52a9` / `v6.1.0`, atau kunci `playwright-${{ runner.os }}-${{ runner.arch }}-${{ hashFiles('frontend/web/package-lock.json') }}`) harus menghemat `>= 11.6s` dibanding unduhan CDN `~8s` sementara tetap menjalankan `playwright install-deps chromium` (`~8s`) dan validasi browser. Pada cache miss, `actions/cache` juga menambah biaya save `~327+ MiB`.
  - Pengukuran `3` sampel sebelum/sesudah di runner Linux GHA belum tersedia (`belum terukur`, karena agent tidak melakukan push ke GitHub).
- **Keputusan:** **Pertahankan instalasi langsung `npx playwright install --with-deps chromium` (jangan aktifkan cache opsional `~/.cache/ms-playwright`)** sesuai aturan plan bahwa optimasi opsional tanpa data pengukuran Linux yang terbukti lolos ambang tidak diaktifkan.

### Verifikasi Lokal
| Pemeriksaan | Hasil | Catatan |
|---|---|---|
| `frontend/web/node_modules/.bin/playwright install --dry-run chromium` | Lulus (`exit 0`) | Playwright `1.65.2` -> `chromium-1255` (`159.0.8154.6`), `ffmpeg-1013`, `chromium_headless_shell-1255` |
| `npx playwright install --with-deps chromium` | Tidak selesai di sandbox | Digantikan `--dry-run` + cache lokal terverifikasi; `--with-deps` Ubuntu `apt-get` hanya berlaku di Linux CI |
| `make test-e2e` (`BypassSandbox: true`, port `20127`) | Lulus (`exit 0`, `2m3s`) | `test:e2e` (`2/2`, `11.5s`), `test:e2e:production-auth` (`8/8`), `test:e2e:dashboard` (`1/1`, `12.5s`) |
| Pengukuran GHA Linux 3x cold/warm | **Belum terukur** | Memerlukan push branch oleh pengguna |

---

## T5. Evaluasi Cache Rust E2E (`e2e-cache-parity`) & Perbandingan PR dengan T1

### 1. Penelusuran Baseline `e2e` (`Swatinem/rust-cache@v2`, Linking, & Launcher)
Dari log GHA 6 PR run sukses pasca-`C1` (`50308082272`, `50303138793`, `50221529873`, `50220045355`, `50218610966`, `50206088358`):
- **Hit rate `Swatinem/rust-cache@v2` (`v0-rust-e2e-Linux-x64-dc146b96-0987a1a9`, ~136 MB):** **6/6 hit (100%)** pada run warm; restore `1s–8s`, post save `0s` (`Cache up-to-date`). Tidak ada cache miss yang tidak perlu -> perubahan key cache tidak terbukti diperlukan.
- **Penyebab dua build tetap memakan `22s–35s` + `23s–35s` (`45s–70s`):** `Swatinem/rust-cache@v2` sengaja tidak menyimpan artifact crate workspace (`server`), sehingga `Compiling server v0.1.0` + linking dijalankan dua kali per run: sekali untuk `--features server/e2e-fixture` dan sekali untuk `--bin server --bin provision_test_auth`.
- **Launcher rebuild & Vite overhead di `make test-e2e`:**
  - `cargo fetch --locked` hanya memakan `0s–1s`.
  - Di dalam `make test-e2e` (`120s–146s`), `playwright.config.ts` (`[WebServer]`) mencatat `Finished release profile [optimized] target(s) in 0.06s–0.09s` (no-op sukses; tidak ada rebuild Cargo di launcher dan tidak ada timeout startup).
  - Catatan observasi (read-only pada `Makefile` & skrip Playwright): `Makefile` (`test-e2e: build-web`) plus `playwright.config.ts`, `run-production-auth-e2e.mjs`, dan `run-dashboard-e2e.mjs` masing-masing menjalankan `vite build` (`~10s–15s` x 4) di samping eksekusi test Playwright.
- **Evaluasi `sccache` (kandidat terpin: `mozilla-actions/sccache-action@fc920bf0ec8de6ee65d409111f7ec508035751ba` / `v0.0.11`):**
  - Karena `Swatinem/rust-cache@v2` sudah meng-cache seluruh crate dependency dan `server` adalah satu crate workspace (yang juga mengalami miss unit kompilasi setiap kali source `apps/server/` berubah, serta linking tidak di-cache oleh `sccache`), manfaat `sccache` pada job `e2e` kemungkinan kecil sementara menambah latensi restore/save cache `sccache`.
  - Data 3 sampel Linux belum tersedia (`belum terukur`, karena branch belum di-push).
- **Keputusan:** **Pertahankan konfigurasi baseline `Swatinem/rust-cache@v2` di job `e2e`** (tanpa menambah `sccache`, tanpa mengubah key, tanpa mengubah izin, dan tanpa berbagi output lintas workflow).

### 2. Verifikasi Lokal Lengkap (Pasca-Suntingan Akhir)
| Pemeriksaan | Hasil | Catatan |
|---|---|---|
| `cargo fetch --locked` | Lulus (`exit 0`) | — |
| `cargo build --release --locked --features server/e2e-fixture` | Lulus (`exit 0`, `57.94s`) | Varian fixture dibangun |
| `cargo build --release --locked --bin server --bin provision_test_auth` | Lulus (`exit 0`, `37.42s`) | Varian production dibangun |
| `make test-e2e` (`BypassSandbox: true`, port `20127`) | Lulus (`exit 0`, `2m3s`) | `test:e2e` `2/2` (`11.5s`, `[WebServer]` Cargo no-op `0.32s`), `test:e2e:production-auth` `8/8`, `test:e2e:dashboard` `1/1` (`12.5s`) |
| `cargo fmt --check` (`BypassSandbox: true`) | Lulus (`exit 0`) | — |
| `cargo test --workspace --offline --locked` (`BypassSandbox: true`) | Lulus (`336/336` passed) | `295 lib + 5 + 5 + 24 main + 2 + 2 + 1 + 2` (`BypassSandbox: true` untuk test loopback TCP) |
| `cargo test --workspace --features server/e2e-fixture --offline --locked` (`BypassSandbox: true`) | Lulus (`337/337` passed) | `295 lib + 5 + 5 + 25 main + 2 + 2 + 1 + 2` |
| `cargo deny check` (`BypassSandbox: true`) | Lulus (`advisories ok, bans ok, licenses ok, sources ok`) | — |
| `npm --prefix frontend/web run check` | Lulus (`0 errors, 0 warnings`) | — |
| `npm --prefix frontend/web run test:unit` | Lulus (`78/78`, `23` suite) | — |
| `npm --prefix frontend/web run build` | Lulus (`✓ built in 7.19s`, 12 CSP hashes) | — |
| `npm --prefix frontend/web audit --omit=dev --audit-level=high` (`BypassSandbox: true`) | Lulus (`found 0 vulnerabilities`) | — |
| `python3` YAML check `.github/workflows/ci.yml` | Lulus (`YAML_OK`) | `actionlint` tidak terpasang secara lokal |

### 3. Perbandingan Keseluruhan PR terhadap T1

| Area / Job | Baseline T1 (GHA `ubuntu-26.04`) | Status Sesudah Perubahan (Lokal + GHA) |
|---|---|---|
| `supply-chain` (`cargo-deny` cold / warm) | Cold `196s` (`cargo install` `173s`), Warm median `18.5s` | Diubah ke `taiki-e/install-action` (`v2.91.3`, `cargo-deny@0.22.3`); **belum terukur di GHA** (menunggu push pengguna) |
| `frontend` & `e2e` (`npm ci`) | `2s–3s` (`npm ci`) | Diubah ke `npm ci --prefer-offline --no-audit`; teruji lokal (`7s`), **belum terukur di GHA** |
| `e2e` (Chromium cache & Rust cache) | `e2e` warm median `232.0s` (cold `443s`/`474s`); Chromium step `21.0s` | Konfigurasi baseline dipertahankan (opsional T3/T5 tidak lolos bukti / **belum terukur di GHA**) |
| `docker-smoke` (`Dockerfile` `cargo-chef`) | Source-changed median `239.5s` (`Build the image` `142.5s`, `cargo build` `112s–115s`); non-source `99.5s` | `Dockerfile` dipecah via `cargo-chef` `v0.1.78` (layer `cook` normal); **belum terukur di Docker lokal / GHA** (OrbStack lokal `Stopped`; menunggu push pengguna) |
| Total PR wall & runner minutes | Wall median `255.0s`, runner median `626.5s` (`10.44m`) | Pengukuran sesudah pada 5 job PR di GHA: **belum terukur** (butuh push branch `ci/optimize-build-cache` & `3` sampel PR run) |




