import { useEffect } from "react";
import {
  MemoryRouter,
  Routes,
  Route,
  Navigate,
} from "react-router-dom";
import { ConfigProvider, App as AntdApp } from "antd";
import zhCN from "antd/locale/zh_CN";

import AppLayout from "@/components/Layout";
import { PAGES, DEFAULT_PATH } from "@/routes/registry";

import { useConfigStore, bindConfigEvents } from "@/stores/configStore";
import { bindLiveEvents, useLiveStore } from "@/stores/liveStore";
import { bindHwEvents, useHwStore } from "@/stores/hwStore";
import { useMcpStore } from "@/stores/mcpStore";
import { useUpdateStore } from "@/stores/updateStore";
import { useAutostartStore } from "@/stores/autostartStore";

import "@/i18n";

export default function App() {
  const load = useConfigStore((s) => s.load);
  const prime = useLiveStore((s) => s.prime);
  const primeHw = useHwStore((s) => s.prime);
  const startAutoUpdateCheck = useUpdateStore((s) => s.startAutoCheck);

  useEffect(() => {
    void load();
    void useAutostartStore.getState().refresh().catch(() => {});
    void useMcpStore.getState().initialize();
    void prime();
    void primeHw();
    void bindConfigEvents();
    void bindLiveEvents();
    void bindHwEvents();
    // Silent background update probe so the About page has a result ready
    // without waiting for the user to click "Check for updates".
    startAutoUpdateCheck();
  }, [load, prime, primeHw, startAutoUpdateCheck]);

  return (
    <ConfigProvider
      locale={zhCN}
      theme={{
        token: {
          colorPrimary: "#267BFF",
          borderRadius: 8,
          colorBgContainer: "#ffffff",
          colorBgLayout: "#f0f2f5",
          fontFamily: "'Segoe UI Variable Text', 'Segoe UI', 'Microsoft YaHei UI', system-ui, sans-serif",
          fontSize: 13,
        },
        components: {
          Menu: {
            itemBorderRadius: 10,
            itemMarginInline: 8,
          },
          Card: {
            borderRadiusLG: 14,
          },
          Collapse: {
            borderRadiusLG: 8,
          },
        },
      }}
    >
      <AntdApp>
        <MemoryRouter future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
          <Routes>
            <Route path="/" element={<AppLayout />}>
              <Route index element={<Navigate to={DEFAULT_PATH} replace />} />
              {PAGES.map((page) => <Route key={page.path} path={page.path} element={page.element} />)}
            </Route>
          </Routes>
        </MemoryRouter>
      </AntdApp>
    </ConfigProvider>
  );
}
