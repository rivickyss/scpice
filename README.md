# scpice

Rebuild standalone **Rust** dari [spicetify/cli](https://github.com/spicetify/cli) untuk Windows, lengkap dengan launcher tanpa jendela CMD, panel kontrol native, auto-update Spotify & aset `spicetify/cli`, serta bootstrapper installer resmi Spotify.

## Download

Ambil paket siap pakai (`scpice-v0.1.0-windows-x64.zip` atau `.rar`) di tab **Releases**, lalu ekstrak ke satu folder dan jalankan `scpice-app.exe`.

## File Utama

| File | Fungsi |
|---|---|
| `scpice-app.exe` | Launcher GUI senyap (tanpa CMD), splash saat patch, Control Panel (`--panel`), dan background watcher (`--watch`) |
| `scpice.exe` | CLI lengkap (pengganti `spicetify.exe`) |
| `auto_update.bat` | Menu `[1]` install / `[2]` uninstall auto-update di Registry (`HKCU\...\Run`), menampilkan status dan popup konfirmasi |

- Ukuran binary rilis: `scpice-app.exe` ~3.28 MB, `scpice.exe` ~3.26 MB (tanpa runtime tambahan).
- Kompatibel dengan `%APPDATA%\spicetify\` (`config-xpui.ini`, `Backup`, `Themes`, `Extensions`, `CustomApps`).
- `css-map.json` dan `jsHelper/*.js` dari `spicetify/cli` `v2.46.7` sudah ter-embed agar tetap berjalan offline.

## Cara Pakai

1. **Buka Spotify + auto-update:** jalankan `scpice-app.exe`. Jika Spotify Desktop belum terpasang, launcher menawarkan unduhan installer resmi (`download.scdn.co/SpotifySetup.exe`, diverifikasi tanda tangan digital Authenticode) lalu otomatis menerapkan Spicetify.
2. **Atur tema & shortcut:** buka `scpice-app.exe --panel` (atau `scpice.exe panel`) untuk memilih tema/skema warna, memasang shortcut `Spotify (scpice)`, mengimpor/menghapus backup Marketplace, dan me-refresh atau me-restore Spotify.
3. **Auto-update saat login Windows:** jalankan `auto_update.bat` lalu pilih `1` untuk memasang ke Registry (bukan `shell:startup`), atau `2` untuk menghapusnya.

## Perintah CLI Populer

```powershell
scpice.exe status                     # Cek status Spotify, backup, rules, tema, shortcut, watcher
scpice.exe update --force             # Sinkronkan css-map.json & jsHelper terbaru dari spicetify/cli
scpice.exe refresh                    # Refresh cepat tema, extension, custom app, dan seed Marketplace
scpice.exe import-marketplace <file>  # Impor file backup JSON/txt Spicetify Marketplace
scpice.exe clear-marketplace-backup   # Hapus backup Marketplace dan matikan auto-seed
scpice.exe install-shortcut           # Pasang shortcut Desktop & Start Menu `Spotify (scpice)`
scpice.exe install-spotify            # Unduh & pasang installer resmi Spotify jika belum ada
scpice.exe restore                    # Kembalikan Spotify ke kondisi stock
```

Jalankan `scpice.exe help` untuk daftar perintah lengkap.

## Catatan

- Tetap membutuhkan **Spotify Desktop resmi** (tidak mem-bundle binary Spotify berhak cipta ke dalam `.exe`).
- Tidak menyertakan fitur bypass iklan / adblock (mengikuti cakupan resmi `spicetify/cli`).
- Backup Marketplace bawaan (`assets/default-marketplace-backup.json`) berisi 12 extension QoL/UI non-adblock dan dapat diganti atau dimatikan kapan saja.
- Jika Spotify merombak struktur bundle JS secara besar sehingga regex di `src/preprocess.rs` atau `src/apply.rs` perlu diubah, binary tetap perlu diperbarui dan di-rebuild.

## Build dari Source

Prasyarat: Rust toolchain (`rustc` dan `cargo`).

```powershell
cargo test --release
cargo build --release --bins
```

Output: `target\release\scpice.exe` dan `target\release\scpice-app.exe`.

## Komunitas

- **Gaming Gang (Community):** [discord.gg/wcDcSmEfPr](https://discord.gg/wcDcSmEfPr) (diskusi, pertanyaan, dan update seputar project ini)

## Lisensi

Mengikuti atribusi **LGPL-2.1** terhadap [spicetify/cli](https://github.com/spicetify/cli). Detail ada di [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
