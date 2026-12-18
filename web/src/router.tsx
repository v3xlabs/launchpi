import { createRootRoute, createRoute, createRouter, redirect } from "@tanstack/solid-router";

import { CellSelection } from "./context/panelDraft";
import { DevicesPage } from "./pages/DevicesPage";
import { PanelPage, PanelsPage } from "./pages/PanelsPage";
import { PluginsPage } from "./pages/PluginsPage";
import { RootLayout } from "./pages/RootLayout";
import { ValuesPage } from "./pages/ValuesPage";

type PanelSearch = { key?: string; dial?: number; };

const searchOf = (cell: CellSelection | null): PanelSearch => {
  if (cell === null) return {};

  return cell.kind === "key" ? { key: `${cell.row + 1}:${cell.column + 1}` } : { dial: cell.index + 1 };
};

const rootRoute = createRootRoute({ component: RootLayout });

const indexRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/",
  beforeLoad: () => {
    throw redirect({ to: "/devices" });
  },
});

const devicesRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "devices",
  component: () => <DevicesPage />,
});

const deviceRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "devices/$surfaceId",
  component: () => {
    const parameters = deviceRoute.useParams();

    return <DevicesPage surfaceId={parameters().surfaceId} />;
  },
});

const panelsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "panels",
  component: () => <PanelsPage />,
});

const panelRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "panels/$panelId",
  validateSearch: (search: Record<string, unknown>): PanelSearch => {
    const key = typeof search.key === "string" && /^\d+:\d+$/.test(search.key) ? search.key : undefined;
    const dial = typeof search.dial === "number" && Number.isSafeInteger(search.dial) ? search.dial : undefined;

    return {
      ...(key !== undefined && { key }),
      ...(dial !== undefined && { dial }),
    };
  },
  component: () => {
    const parameters = panelRoute.useParams();
    const search = panelRoute.useSearch();
    const navigate = panelRoute.useNavigate();
    const cellFromLabels = (): CellSelection | null => {
      const { key: keyLabel, dial: dialLabel } = search();

      if (keyLabel !== undefined) {
        const [rowLabel, columnLabel] = keyLabel.split(":").map(Number);

        return { kind: "key", column: columnLabel - 1, row: rowLabel - 1 };
      }

      return dialLabel === undefined ? null : { kind: "dial", index: dialLabel - 1 };
    };

    return (
      <PanelPage
        panelId={parameters().panelId}
        cell={cellFromLabels()}
        onCellChange={next => void navigate({ search: searchOf(next), replace: true })}
      />
    );
  },
});

const pluginsRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "plugins",
  component: () => <PluginsPage />,
});

const pluginRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "plugins/$integrationId",
  component: () => {
    const parameters = pluginRoute.useParams();

    return <PluginsPage integrationId={parameters().integrationId} />;
  },
});

const valuesRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "values",
  component: () => <ValuesPage />,
});

const routeTree = rootRoute.addChildren([
  indexRoute,
  devicesRoute,
  deviceRoute,
  panelsRoute,
  panelRoute,
  pluginsRoute,
  pluginRoute,
  valuesRoute,
]);

export const router = createRouter({ routeTree });

declare module "@tanstack/solid-router" {
  interface Register {
    router: typeof router;
  }
}
