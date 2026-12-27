import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";

function Installer() {
  const [progressMsg, setProgressMsg] = useState("Запуск проверки...");
  const [progressPct, setProgressPct] = useState(0);
  const [logs, setLogs] = useState([]);
  const logRef = useRef(null);

  const handleClose = async () => {
    await getCurrentWindow().close();
  };

  const addLog = (message) => {
    const time = new Date().toLocaleTimeString([], {
      hour12: false,
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    });
    setLogs((prev) => [...prev, { time, message }]);
  };

  useEffect(() => {
    if (logRef.current) {
      logRef.current.scrollTop = logRef.current.scrollHeight;
    }
  }, [logs]);

  useEffect(() => {
    const timer = setTimeout(() => {
      invoke("init_installer").catch((err) => {
        addLog(`Ошибка: ${err}`);
      });
    }, 600);
    return () => clearTimeout(timer);
  }, []);

  useEffect(() => {
    const unlisten = listen("installer-progress", (e) => {
      addLog(e.payload.message);
      setProgressMsg(e.payload.message);
      setProgressPct(e.payload.percent);
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  useEffect(() => {
    const unlisten = listen("close-installer", (e) => {
      if (e.payload) {
        setTimeout(() => {
          handleClose();
        }, 1200);
      }
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  return (
    <div className="fixed inset-0 bg-slate-950 text-slate-200 antialiased flex items-center justify-center overflow-hidden z-50">
      <div className="absolute inset-0 overflow-hidden pointer-events-none">
        <div className="absolute -top-24 -left-24 w-96 h-96 bg-brand-600/10 rounded-full blur-[100px]"></div>
        <div className="absolute -bottom-24 -right-24 w-96 h-96 bg-emerald-600/10 rounded-full blur-[100px]"></div>
      </div>

      <div className="relative z-10 w-[430px] p-7 glass rounded-3xl shadow-2xl">
        <div className="text-center mb-6">
          <h1 className="text-xl font-bold text-white mb-1 tracking-tight">
            Настройка компонентов AWC
          </h1>
          <p className="text-slate-400 text-xs">
            Проверка библиотек и регистрация виртуальной веб-камеры...
          </p>
        </div>

        <div className="mb-5 overflow-hidden">
          <div
            ref={logRef}
            className="bg-black/50 border border-slate-800 rounded-xl p-3.5 h-56 overflow-y-auto font-mono text-[11px] text-slate-300 space-y-1.5"
          >
            {logs.map((item, idx) => (
              <div key={idx} className={item.message.includes("Ошибка") ? "text-red-400" : ""}>
                <span className="text-slate-600">[{item.time}]</span> {item.message}
              </div>
            ))}
          </div>
        </div>

        <div className="space-y-3">
          <div className="flex items-center gap-2">
            <div className="w-full bg-slate-800 rounded-full h-2 overflow-hidden">
              <div
                className="bg-linear-to-r from-brand-500 to-emerald-500 h-full transition-all duration-300 ease-out"
                style={{ width: `${progressPct}%` }}
              ></div>
            </div>
            <div className="font-mono text-xs text-slate-400 w-10 text-right">
              {progressPct}%
            </div>
          </div>

          <div className="text-center text-xs font-medium text-slate-300">
            {progressMsg}
          </div>
        </div>

        <button
          onClick={handleClose}
          className="w-full mt-5 py-2.5 bg-slate-800 hover:bg-slate-700 text-white text-sm font-semibold rounded-xl transition-all active:scale-95 cursor-pointer"
        >
          Закрыть окно проверки
        </button>
      </div>
    </div>
  );
}

export default Installer;
