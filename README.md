# Steam Playtime Atlas

A lightweight, privacy-first Steam playtime tracker for Windows, built with Rust, SQLite and standalone HTML dashboards.

**M0 · Requirements defined.** This repository currently contains the design and acceptance criteria. There is no runnable build yet. [Start with the project brief](docs/initial_need/00_PROJECT_PROPOSAL.md).

## What counts as playtime?

Suppose XXGame runs from 20:00 to 23:00 and another game runs from 21:00 to 22:00. The report will show three hours for XXGame, one hour for the other game and **three hours overall**. The shared hour counts once in the daily total.

Atlas will reconstruct sessions from the Steam logs still available on the PC. The earliest recoverable date depends on which logs Steam has kept. It will record start and end times, preserve short runs, and flag missing information for review. Loading screens, idle time and time in the background count toward runtime.

## Planned workflow

- **Run once** to reconcile Steam’s current and rotated logs with local history, refresh the report and exit.
- **Stay in the Windows tray** to follow log changes and capture process exits without a permanent application window.
- **Open `Dashboard.html`** in a browser to explore a self-contained, offline snapshot. Start a local editing session from the tray to confirm a recovery, correct a time or undo a change.
- **Keep the original record.** A correction adds a version with the previous and new values, the time of the change and an optional reason. Later scans leave that decision intact.

## Data stays on the PC

The application will make no Internet or LAN requests. Editing uses a short-lived service bound to `127.0.0.1`. The collector reads Steam and Windows records in place and keeps structured session data without archiving the source logs.

> **The HTML report contains readable personal history.** Database encryption does not protect this file. Keep reports, keys, databases and real logs out of public repositories.

## 中文说明

Steam Playtime Atlas 是一款面向 Windows 的本地 Steam 游戏时间记录工具。目前已完成 M0 立项，后续实现将支持按需同步与 Win32 托盘常驻。项目只统计本机可识别的运行时段，支持保留每款游戏的独立时长、合并全局重叠时间，以及逐场修正和撤销。

[立项与文档索引](docs/initial_need/00_PROJECT_PROPOSAL.md) · [产品需求](docs/initial_need/01_PRODUCT_REQUIREMENTS.md) · [架构与运行方式](docs/initial_need/02_SYSTEM_ARCHITECTURE.md) · [虚拟机验收计划](docs/initial_need/07_ACCEPTANCE_CRITERIA.md)

## Project status and license

This independent project is unaffiliated with Valve. No project license has been selected.
