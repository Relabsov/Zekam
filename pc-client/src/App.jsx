import "./App.css";
import Home from "./pages/Home";
import Installer from "./components/Installer";
import { BrowserRouter, Routes, Route } from "react-router-dom";
import { Window } from "@tauri-apps/api/window";
import { Menu, MenuItem } from "@tauri-apps/api/menu";
import { exit, relaunch } from "@tauri-apps/plugin-process";
import { WebviewWindow } from "@tauri-apps/api/webviewWindow";
import { invoke } from "@tauri-apps/api/core";
import { useEffect } from "react";
import { load } from "@tauri-apps/plugin-store";

function App() {
  const setupMenu = async () => {
    try {
      const menu = await Menu.new({
        items: [
          {
            id: "file",
            text: "Файл",
            items: [
              await MenuItem.new({
                id: "hide_tray",
                text: "Свернуть в трей",
                action: () => invoke("hide_to_tray"),
              }),
              await MenuItem.new({
                id: "restart",
                text: "Перезапустить",
                action: () => relaunch(),
              }),
              await MenuItem.new({
                id: "quit",
                text: "Выход полностью",
                action: async () => {
                  await invoke("stop_sender").catch(() => {});
                  await exit(0);
                },
              }),
            ],
          },
          {
            id: "tools",
            text: "Инструменты",
            items: [
              await MenuItem.new({
                id: "setup",
                text: "Проверка и регистрация драйвера вебки",
                action: () => startAutoInstall(),
              }),
            ],
          },
        ],
      });
      await menu.setAsAppMenu();
    } catch (e) {
      console.error("Menu setup error:", e);
    }
  };

  useEffect(() => {
    setupMenu();
    const initStore = async () => {
      try {
        const store = await load("settings.json", { autoSave: false });
        const value = await store.get("isFirstRun");
        if (value === true || value === undefined || value === null) {
          await store.set("isFirstRun", false);
          await store.save();
          await startAutoInstall();
        }
      } catch (e) {
        console.error("Store init error:", e);
      }
    };
    initStore();
  }, []);

  const startAutoInstall = async () => {
    const existing = await Window.getByLabel("Installer");
    if (existing) {
      await existing.setFocus();
      return;
    }

    const installerWindow = new WebviewWindow("Installer", {
      url: "/installer",
      width: 480,
      height: 580,
      center: true,
      decorations: false,
    });

    installerWindow.once("tauri://destroyed", () => {
      setupMenu();
    });
  };

  return (
    <BrowserRouter>
      <Routes>
        <Route path="/" element={<Home />} />
        <Route path="/installer" element={<Installer />} />
      </Routes>
    </BrowserRouter>
  );
}

export default App;
