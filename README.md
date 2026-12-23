# Geister Hub v2.0（純原生 Rust `egui` 桌面版）

> 所在分支：`main` / `feat/native-egui` ｜ 舊版零依賴 HTML 穩定版分支：`legacy/v1-html`（Tag：`v1.0-html-stable`）

完全離線、**零 `127.0.0.1` 本機通道、免 Chrome** 的純原生 macOS 桌面工作台，使用 Rust `eframe` / `egui` 撰寫，關視窗即退出。

## 功能總覽（12 大分頁）
1. **ATP 積分排名**：支援滾動視窗（預設最近 12 場）與歷史全部；計入 `knockout_*.txt`、`league_*.txt`、`swiss_*.txt`，完賽自動結算並同步更新 `ATP排名榜.md`。
2. **隨機淘汰賽**：可點選 AI 標籤切換排除（含 `預設排除` / `全部參賽` / `只留主力`），自動處理輪空與加賽。
3. **自我進化**：支援全部 14 支可進化 AI（`v15, v15-a, v16, v14, v13, v12, v11, v10, v9, v8, v7, v5, v4, v2`），晉升自動寫回 `.json` 與 `.cpp` 並以 `g++` 重編譯。
4. **微調進化（Coordinate Ascent）**：逐一調整單一參數 ±步幅，複驗通過才晉升。
5. **共同進化（Co-Evolution）**：兩支 AI 輪流突變互打，通過自檢才升級。
6. **自訂單挑對戰**：任意兩支 AI 交換先後手對戰（不計入 ATP）。
7. **視覺化棋譜檢視器**：原生 6×6 幽靈棋盤、藍/紅圓點、P2 顯示 `甲乙丙丁戊己庚辛`，支援播放/暫停/拉桿跳步。
8. **AI 陣容一覽**：自動偵測 `v0–v16`、`v15-a`、`v8-b–v16-b`、`uct`、`random` 執行檔狀態。
9. **Alpha-Beta 開局庫**：即時讀取 `開局庫/opening_book.json`。
10. **巡迴循環聯賽**：全部參賽 AI 兩兩對戰，結果存為 `棋譜紀錄/league_*.txt`。
11. **棋譜統計分析**：快速掃描最新 40 份棋譜，統計結束原因、佈陣勝率、高頻開局第 1 步。
12. **瑞士制正式模擬賽**：依期末賽規則（4/5 輪、奇數自動補 `random`、20 局/輪、45s/局 ≈ `450ms/步`、200 步和局、勝 3 / 和 1 / 敗 0）。

## 編譯與啟動
```bash
cargo build --release
./target/release/geister_hub          # 啟動純原生 egui 視窗
./target/release/geister_hub cli      # 啟動終端機文字選單
./target/release/geister_hub atp      # 更新 ATP 排行榜
./target/release/geister_hub ko 20 50 # CLI 跑隨機淘汰賽
```
- macOS 打包後可直接雙擊 `Geister Hub.app`。
- 可透過環境變數 `GEISTER_HW2_DIR=/你的hw2路徑` 指定工作目錄。

## 還原舊版零依賴 HTML 版（`v1.0-html-stable`）
- 直接雙擊：`Geister Hub (v1.0 穩定版).app`
- 或切換分支：`git checkout legacy/v1-html && cargo build --release`
