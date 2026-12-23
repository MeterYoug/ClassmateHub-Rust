<div align="center">

<img src="../../public/logo.svg" width="80" height="80" alt="">

# ClassmateHub 班伴

**An offline desktop app for teachers to arrange classroom seating and manage grades**

No server setup · No account required · Core features work offline · Windows / macOS / Linux

[![Release](https://img.shields.io/badge/Release-Public%20beta-5243e8?style=flat-square)](https://github.com/MeterYoug/ClassmateHub-Rust/releases/latest)
[![Stack](https://img.shields.io/badge/Stack-Tauri%20v2%20%2B%20Vue%203%20%2B%20Rust-6457ca?style=flat-square)](../project-overview.md)
[![Offline](https://img.shields.io/badge/Seating-Offline-117659?style=flat-square)](#features)
[![License](https://img.shields.io/badge/License-MIT-475569?style=flat-square)](../../LICENSE)

[简体中文](../../README.md) · **English** · [繁體中文](README.zh-Hant.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

[Downloads](https://github.com/MeterYoug/ClassmateHub-Rust/releases/latest) · [Screenshots](#screenshots) · [Features](#features) · [Usage and upgrades](#usage-and-upgrades) · [Local development](#local-development)

</div>

---

**ClassmateHub** helps teachers manage several classes on one computer. Import rosters and grades, draw the room, and set rules for front rows and desk partners. Generate a plan offline, drag students to swap seats, then project the chart for roll call or export it as PNG, Excel, or PDF.

## Downloads and platform support

Get installers, the update manifest, and checksum files from the [latest public beta release](https://github.com/MeterYoug/ClassmateHub-Rust/releases/latest). · [v0.2.1 release notes](https://github.com/MeterYoug/ClassmateHub-Rust/releases/tag/v0.2.1)

| Platform | Package format | Build and test status | Notes |
| --- | --- | --- | --- |
| **Windows 10/11 x64** | NSIS installer `.exe`, portable `.zip` | Automated tests, packaging, and ZIP extraction verified. Testing on a Windows 10 machine is pending. | The installer bundles the offline WebView2 installer and supports in-place upgrades. The portable version uses the system's existing WebView2 Runtime. |
| **macOS (Apple Silicon)** | `.dmg` (macOS 15.0 or later) | Automated tests and packaging passed on GitHub Actions | **Installation, runtime, and upgrades have yet to be tested on a physical machine.** |
| **Ubuntu 24.04 LTS x64** | `.deb` (`classmatehub`) | Automated tests and packaging passed on GitHub Actions | **Installation, runtime, and upgrades have yet to be tested on a physical machine.** |

> [!NOTE]
> On macOS and Linux, verification so far covers automated tests and packaging on GitHub Actions. On Windows 10/11 x64, close ClassmateHub before running a new installer for an in-place upgrade. Local data is stored separately and is kept during in-place upgrades and standard uninstallation. The Windows installer is unsigned and the macOS app has not been notarized.

## Screenshots

> These screenshots show the Windows interface in v0.2.1 with fictional classes and grades. Each screen uses a different theme. Switch themes in the lower left.

### 1. Dashboard

Check seat capacity, follow reminders to sync grades or confirm exam seating, and select a class to see grade bands and students who may need a seat change. The six setup steps are below the class overview.

![Dashboard](../images/en/dashboard.png)

### 2. Smart seating and live rule scoring

Generate a plan offline and check each rule’s score on the right. Drag students to swap seats or lock seats you want to keep. In large rooms, scroll the chart in either direction while the toolbar stays in view.

![Smart seating and live rule scoring](../images/en/seating.png)

### 3. Visual classroom layout editor

Set the podium on any of the four sides, draw seats, aisles, and unavailable positions, and define desk-mate groups. Click a row or column number to edit it in bulk. The editor shows a running count of usable seats.

![Visual classroom layout editor](../images/en/classroom-layout.png)

### 4. Score review and grade bands

Explore averages, medians, score ranges, and grade bands for a subject or the overall total. Compare two exams or follow one student’s results over time.

![Score review and grade bands](../images/en/scores.png)

### 5. About and online updates

Check the app version, platform, database schema version, and local data folder. Choose **Check for updates** to find a package for your operating system and processor. The check sends no student or class records.

![About and online updates](../images/en/about.png)

## Features

| Module | Capabilities |
| --- | --- |
| **Dashboard and search** | Press `Ctrl+F` or `Cmd+F` to search across classes for students, classes, exams, seating plans, and exam arrangements. In classroom mode, `Ctrl+F` or `Ctrl+K` locates a student. Use `Cmd` on macOS. |
| **Student notes** | Keep categorized notes on seating, learning, and support in each student’s record. Notes stay on the device and are included in full backups. |
| **Themes** | Choose one of five themes in the sidebar. The app remembers your choice. |
| **Class data and new-term copying** | Manage grades from the first year of primary school through the final year of high school, with linked default subjects. Filter records, validate forms, deactivate records in bulk, and export to Excel. The unified Excel Import Assistant opens `.xlsx` workbooks natively, lets you choose a sheet, set the actual header row, preview sample rows, and map columns (standard templates pass straight through). The new-term workflow determines the target school year and term and lets you copy students, relationships, rules, and the default classroom layout. |
| **Exams and grades** | Download `.xlsx` templates or use the unified Excel Import Assistant (sheet picker, header-row selector, subject-ID column mapping, whole-batch preflight validation, and per-student overwrite protection). Leave subject scores blank to keep existing values, or use `缺考` for absent and `清空` to clear a grade. New exams assign A–D bands by overall class rank and can sync them to student records, while older exams remain compatible with percentage scoring. Built-in Grade Review runs offline with subject/total distributions, two-exam comparisons (full sample vs. matched cohort averages and scale checks), and individual student trend charts. |
| **Classroom layout and rules** | Place the podium on any side, draw on a grid, edit complete rows or columns, and manage individual seats in the advanced seat editor. Set front-row requirements, forbid sharing a desk or sitting next to certain students, or prefer desk mates. Set hard and soft rules for eyesight, height, gender, grades, and behavior. |
| **Smart seating, Classroom Mode, and exports** | Generate repeatable plans with a fixed seed, run periodic seat rotation based on the active plan and past history (reducing consecutive back-row seating and repeated desk mates with live rotation stats), place empty seats at the bottom right by default, or create a blank plan manually. Move and swap seats by dragging, undo and redo, lock seats in bulk, manage plans, archive older plans for the same class, and compare changes. Open fullscreen Classroom Mode projection (displaying only names and seat coordinates, with view switching, name lookup, non-repeating random student picker, and automatic concealment on app lock). Export student or teacher versions as PNG, Excel, or landscape A4 PDF. |
| **Classroom groups (offline)** | Standalone top-level page supporting random and balanced grouping by group count or max group size (balancing gender, student A–E grade bands, discipline spread, and optional student relationship constraints). Supports moving and swapping members, setting group leaders, renaming groups, adding/removing empty groups, ungrouped pool, undo/reset, zero-sensitive-field fullscreen projection, and native `.xlsx` export (session-only draft per class). |
| **Exam room arrangement** | Select examinees across multiple classes and reuse classroom templates to build multiple exam rooms. Seats one examinee per open seat, fills rooms sequentially by default, and optionally distributes proportionally by capacity or disperses same-class neighbors. Supports blocking seats, locking seats, cross-room seat swaps, and saving drafts. Confirmed arrangements can be reprinted as-is or cloned as a revision. Exports combined workbooks, per-class notice sheets, and room PNG/PDF charts. |
| **Full database backups and rollback** | Export consistent `.classmatehub-backup` files with the SQLite Online Backup API. An overwrite restore performs a read-only preflight check and creates a restore point. It rolls back automatically if validation fails or restoration is interrupted. |
| **Optional AI seating with de-identified data** | Choose from provider presets, discover models, test connections, and set a default model. Each request requires confirmation of the service URL, model, and payload. It uses one-time IDs, seat coordinates, and hard constraints. Student names, IDs, and grades stay on the device. |
| **Optional local app lock** | Disabled by default. Supports a startup unlock password, one-click lock (`Ctrl+Shift+L` / `Cmd+Shift+L`), optional idle auto-lock, and one-time recovery code reset. Enforced centrally at the Rust IPC layer to protect access through the app UI; does not encrypt the local SQLite database or backup files. |
| **About and updates** | When prompted by the user, make a read-only query to `ClassmateHub-Rust` using `latest.json` or the Releases API. Set a custom HTTPS manifest URL and save the installer from inside the app. |

## Usage and upgrades

<details>
<summary><strong>Class data, Excel imports, and grading rules</strong></summary>

- **Student import.** Download the template from Student Management → Import Students. Columns include student ID, name, gender, height, eyesight, behavior, grade band, special needs, sort order, and notes. When updating existing students in the current class by ID, blank optional cells keep their existing values.
- **Grade import and bands.** Use an `.xlsx` file and keep student IDs formatted as text. The app recalculates totals and ranks. Blank cells keep existing scores. Enter `缺考` to mark a student absent or `清空` to clear a score. New exams divide the class into four bands, A through D, by overall rank. Older exams keep their percentage-based method by default and can be switched when editing the exam.
- **Ranking and subject headers.** With rank-based bands, a student needs a numeric score in at least one subject that counts toward the total to be ranked. A recorded zero counts. If a subject shares a name with a header such as `等级` (Band) or `总分` (Total), download the exam's template and enter scores in the designated subject column.
- **Rules and safeguards.** Before shrinking a classroom layout, disable seats outside the new bounds in the advanced seat editor. Existing custom or invalid rules can be disabled while preserving their configuration. The app warns about unsaved work when switching pages or classes or closing the window, and checks for concurrent changes when saving existing records.

</details>

<details>
<summary><strong>Seating, exports, backups, and AI privacy</strong></summary>

- **Seating and snapshots.** New plans pair neighboring seats in the same row by default, with custom desk-mate groups taking priority. Saving a plan captures the current roster, layout, and rules, keeping past plans stable when base records change.
- **Views and seating chart exports.** The teacher view rotates the podium and seating chart 180°, while seat numbers remain tied to the classroom layout. PNG, Excel, and PDF use the selected view. PNG and PDF use white backgrounds and black borders for monochrome printing, with row numbers on the left, column numbers at the top, centered names, and no rule scores. PDF fits the whole chart onto one landscape A4 page. The teacher's Excel export retains student IDs and seat lock markers, along with a rule scores worksheet.
- **Backup and restore.** Keep backups secure because they contain student records, grades, and past seating plans. Backups exclude system credentials and logs. Reconfigure AI endpoints and credentials after restoring on another device.
- **Exam seating.** Open Exam Rooms from the sidebar, choose participating classes and rooms, generate assignments, adjust seats if needed, review same-class neighbor notices, and confirm.
- **Database upgrades.** Versions `0.2.0` and `0.2.1` both use schema version 7. Export a full backup before upgrading. To return to `0.1.12`, use that version to restore the schema 6 backup you made before upgrading.
- **AI seating and fallback.** On Windows, AI credentials use the system credential store. Connection tests send only a fixed text string. AI plans must pass local hard-constraint validation before they can be saved. On failure, the app waits for the teacher to choose local smart seating, which reuses the same plan snapshot, locked seats, and seed.

</details>

<details>
<summary><strong>Windows in-place upgrades and updates from 0.1.8</strong></summary>

- **Windows in-place upgrade.** From the same Windows account, close ClassmateHub and run the new NSIS installer. The installer defaults to upgrading in place while retaining local data and using the existing installation directory.
- **Online updates.** Builds from the current source check `ClassmateHub-Rust` by default when you select Check for Updates in About & Updates.
- **Updating from versions `0.1.8` through `0.2.1`.** In About & Updates → Advanced Options, enter the following URL and check for updates using that address.
  ```text
  https://github.com/MeterYoug/ClassmateHub-Rust/releases/latest/download/latest.json
  ```

</details>

## Local development

The app supports switching between Simplified Chinese, Traditional Chinese, English, Japanese, and Korean from the top-right corner. Simplified Chinese is the default, and your choice is saved locally. Excel imports continue to recognize the existing column headers and status keywords (`缺考`, `清空`).

Install Node.js, npm, and the Rust toolchain. On Windows, also install Visual Studio C++ Build Tools and the WebView2 Runtime. See the [project overview (Simplified Chinese)](../project-overview.md) for packaging prerequisites by platform.

```powershell
# Install frontend dependencies
npm ci

# Start the desktop app in development mode (the first run compiles Rust dependencies)
npm run tauri dev

# Build the frontend only (a standalone browser has no desktop commands)
npm run build
```

## Project documentation and license

| Document | Description |
| --- | --- |
| [Project overview and technical design (Simplified Chinese)](../project-overview.md) | Product scope, database schema, seating engine, backups and restores, and packaging on all three platforms |
| [MIT License](../../LICENSE) | Open-source license for the project |
