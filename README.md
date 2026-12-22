# Geister Hub v1.0（零依賴 Rust HTML 桌面版＋CLI）

> 所在分支：`main`（穩定版 Tag：`v1.0-html-stable`）｜ 純原生視窗版分支：`feat/native-egui`

**零外部 crate 依賴**（純 Rust `std`）、離線可編譯（約 2 秒完成）的 Geister（幽靈棋）多核心實驗與對戰中控台。內建本機 `127.0.0.1:18765` HTTP/JSON 伺服器，搭配 Chrome `--app` 呈現深色三欄式工作台介面（不連外部網路）。

## 功能總覽（12 大分頁）
1. **ATP 積分排名**：支援滾動視窗（預設最近 12 場）與歷史全部；計入 `knockout_*.txt`、`league_*.txt`、`swiss_*.txt`，完賽自動結算並同步更新 `ATP排名榜.md`。
2. **隨機淘汰賽**：可點選 AI 標籤切換排除（含 `預設排除` / `全部參賽` / `只留主力`），自動處理輪空與加賽。
3. **自我進化**：支援全部 14 支可進化 AI（`v15, v15-a, v16, v14, v13, v12, v11, v10, v9, v8, v7, v5, v4, v2`），晉升自動寫回 `.json` 與 `.cpp` 並以 `g++` 重編譯。
4. **微調進化（Coordinate Ascent）**：逐一調整單一參數 ±步幅，複驗通過才晉升。
5. **共同進化（Co-Evolution）**：兩支 AI 輪流突變互打，通過自檢才升級。
6. **自訂單挑對戰**：任意兩支 AI 交換先後手對戰（不計入 ATP）。
7. **視覺化棋譜檢視器**：6×6 幽靈棋盤、藍/紅圓點、P2 顯示 `甲乙丙丁戊己庚辛`，支援播放/暫停/拉桿跳步。
8. **AI 陣容一覽**：自動偵測 `v0–v16`、`v15-a`、`uct`、`random` 執行檔狀態。
9. **Alpha-Beta 開局庫**：即時讀取 `開局庫/opening_book.json` 與後手 P2 應對表。
10. **巡迴循環聯賽**：全部參賽 AI 兩兩對戰，結果存為 `棋譜紀錄/league_*.txt`。
11. **棋譜統計分析**：快速掃描最新 40 份棋譜，統計結束原因、佈陣勝率、高頻開局第 1 步。
12. **瑞士制正式模擬賽**：依期末賽規則（4/5 輪、奇數自動補 `random`、20 局/輪、45s/局 ≈ `450ms/步`、200 步和局、勝 3 / 和 1 / 敗 0）。

## 編譯與啟動
```bash
cargo build --release
./target/release/geister_hub gui 18765  # 啟動深色三欄視窗介面（離線 localhost）
./target/release/geister_hub            # 啟動終端機文字選單
./target/release/geister_hub atp        # 更新 ATP 排行榜
./target/release/geister_hub ko 20 50   # CLI 跑隨機淘汰賽
```
- 可透過環境變數 `GEISTER_HW2_DIR=/你的hw2路徑` 指定工作目錄。
- 若想使用 **無 `127.0.0.1` 本機通道、關視窗即退出** 的版本，請切換至 `feat/native-egui` 分支：
  ```bash
  git checkout feat/native-egui && cargo build --release
  ```
