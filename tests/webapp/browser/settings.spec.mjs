import { test, expect } from "@playwright/test";
import { readFile } from "node:fs/promises";

const root = new URL("../../../packages/netaudio/src/netaudio/daemon/http/webapp/", import.meta.url);

const danteInterface = {
  name: null,
  source: "default",
  address: null,
  state: "all_interfaces",
  changeable: true,
  interfaces: [
    { name: "enp1s0", addresses: ["192.168.30.235"] },
    { name: "enp1s0.20", addresses: ["192.168.20.247"] },
    { name: "enp5s0", addresses: [] },
  ],
};

const panel = (page, title) => page.locator("section").filter({ has: page.getByRole("heading", { name: title, exact: true }) });

async function serveWebapp(route, path) {
  try {
    return await route.fulfill({ body: await readFile(new URL(path, root)), contentType: path.endsWith(".js") ? "text/javascript" : path.endsWith(".css") ? "text/css" : "text/html" });
  } catch { return route.fulfill({ status: 404 }); }
}

test("the Dante interface setting saves a choice and shows the daemon's state after it restarts", async ({ page }) => {
  const writes = [];
  let current = danteInterface;
  let restarting = false;
  await page.route("**/*", async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.hostname !== "netaudio.test") return route.abort();
    const json = (value, status = 200) => route.fulfill({ status, contentType: "application/json", body: JSON.stringify(value) });
    if (url.pathname === "/events") return route.fulfill({ contentType: "text/event-stream", body: 'data: {"event":"snapshot","devices":{}}\n\n' });
    if (url.pathname === "/settings" && request.headers().accept === "application/json") return json({ monitoring_port: 8762, active_monitoring_port: 8762 });
    if (url.pathname === "/dante-interface" && request.method() === "PUT") {
      writes.push(request.postDataJSON());
      const { name } = writes.at(-1);
      current = { ...danteInterface, name, source: "preference", address: "192.168.20.247", state: "watching" };
      restarting = true;
      return json({ name, restarting: true }, 202);
    }
    if (url.pathname === "/dante-interface") {
      if (restarting) {
        restarting = false;
        return route.abort("connectionrefused");
      }
      return json(current);
    }
    return serveWebapp(route, url.pathname === "/settings" ? "index.html" : url.pathname.slice(1));
  });
  await page.goto("http://netaudio.test/settings");
  const section = panel(page, "Dante interface");
  const select = section.getByRole("combobox", { name: "Interface" });
  const save = section.getByRole("button", { name: "Save", exact: true });
  await expect(section.getByText("Using every interface")).toBeVisible();
  await expect(select).toHaveValue("");
  await expect(save).toBeDisabled();
  await expect(select.locator("option", { hasText: "enp5s0 (no IPv4 address)" })).toBeDisabled();
  await select.selectOption("enp1s0.20");
  await expect(save).toBeEnabled();
  await save.click();
  await expect(section.getByText("Using enp1s0.20 (192.168.20.247)")).toBeVisible({ timeout: 10000 });
  await expect(select).toHaveValue("enp1s0.20");
  await expect(save).toBeDisabled();
  expect(writes).toEqual([{ name: "enp1s0.20" }]);
});

test("Settings shows a newer release from the daemon's update check", async ({ page }) => {
  await page.route("**/*", async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.hostname !== "netaudio.test") return route.abort();
    const json = (value) => route.fulfill({ contentType: "application/json", body: JSON.stringify(value) });
    if (url.pathname === "/events") return route.fulfill({ contentType: "text/event-stream", body: 'data: {"event":"snapshot","devices":{}}\n\n' });
    if (url.pathname === "/settings" && request.headers().accept === "application/json") return json({ monitoring_port: 8762, active_monitoring_port: 8762 });
    if (url.pathname === "/dante-interface") return json(danteInterface);
    if (url.pathname === "/updates") {
      return json({
        enabled: true,
        running: "3.0.0",
        latest: "3.1.0",
        url: "https://github.com/BRCook/netaudio/releases/tag/v3.1.0",
        available: true,
        checked: "2026-12-09T14:02:11Z",
        error: null,
      });
    }
    return serveWebapp(route, url.pathname === "/settings" ? "index.html" : url.pathname.slice(1));
  });
  await page.goto("http://netaudio.test/settings");
  const notice = page.getByRole("status").filter({ hasText: "netaudio 3.1.0 is available" });
  await expect(notice).toContainText("This is 3.0.0.");
  await expect(notice.getByRole("link", { name: "Release notes" })).toHaveAttribute("href", "https://github.com/BRCook/netaudio/releases/tag/v3.1.0");
  await expect(notice).toContainText("sudo brcook-netaudio upgrade");
});

test("the Dante interface setting is read-only when the --interface option sets it", async ({ page }) => {
  await page.route("**/*", async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.hostname !== "netaudio.test") return route.abort();
    const json = (value) => route.fulfill({ contentType: "application/json", body: JSON.stringify(value) });
    if (url.pathname === "/events") return route.fulfill({ contentType: "text/event-stream", body: 'data: {"event":"snapshot","devices":{}}\n\n' });
    if (url.pathname === "/settings" && request.headers().accept === "application/json") return json({ monitoring_port: 8762, active_monitoring_port: 8762 });
    if (url.pathname === "/dante-interface") return json({ ...danteInterface, name: "enp1s0.20", source: "argument", address: "192.168.20.247", state: "watching", changeable: false });
    return serveWebapp(route, url.pathname === "/settings" ? "index.html" : url.pathname.slice(1));
  });
  await page.goto("http://netaudio.test/settings");
  const section = panel(page, "Dante interface");
  await expect(section.getByText("Set by the --interface option.")).toBeVisible();
  await expect(section.getByRole("combobox", { name: "Interface" })).toBeDisabled();
});

test("metering settings fit the viewport and save only an edited port", async ({ page }) => {
  const writes = [];
  let settings = { monitoring_port: 8752, active_monitoring_port: 8752 };
  await page.route("**/*", async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.hostname !== "netaudio.test") return route.abort();
    const json = (value) => route.fulfill({ contentType: "application/json", body: JSON.stringify(value) });
    if (url.pathname === "/events") return route.fulfill({ contentType: "text/event-stream", body: 'data: {"event":"snapshot","devices":{}}\n\n' });
    if (url.pathname === "/settings/monitoring") {
      writes.push(request.postDataJSON());
      settings = { monitoring_port: writes.at(-1).port, active_monitoring_port: writes.at(-1).port };
      return json(settings);
    }
    if (url.pathname === "/settings" && request.headers().accept === "application/json") return json(settings);
    if (url.pathname === "/dante-interface") return json(danteInterface);
    const path = url.pathname === "/settings" ? "index.html" : url.pathname.slice(1);
    try {
      return route.fulfill({ body: await readFile(new URL(path, root)), contentType: path.endsWith(".js") ? "text/javascript" : path.endsWith(".css") ? "text/css" : "text/html" });
    } catch { return route.fulfill({ status: 404 }); }
  });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("http://netaudio.test/settings");
  await expect(page.getByRole("heading", { name: "Metering", exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Monitoring", exact: true })).toHaveCount(0);
  const port = page.getByRole("spinbutton", { name: "UDP port" });
  const save = panel(page, "Metering").getByRole("button", { name: "Save", exact: true });
  await expect(port).toHaveValue("8752");
  await expect(save).toBeDisabled();
  const fieldBox = await port.boundingBox();
  const saveBox = await save.boundingBox();
  expect(saveBox.x).toBe(fieldBox.x);
  expect(saveBox.y).toBeGreaterThan(fieldBox.y + fieldBox.height);
  expect(fieldBox.width).toBeLessThanOrEqual(160);
  await port.fill("8751");
  await expect(page.getByRole("alert")).toContainText("Dante Controller meters on UDP 8751");
  expect(writes).toEqual([]);
  await port.fill("8760");
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(save).toBeEnabled();
  await save.click();
  await expect(save).toBeDisabled();
  expect(writes).toEqual([{ port: 8760 }]);
  await page.setViewportSize({ width: 390, height: 844 });
  expect((await port.boundingBox()).x + (await port.boundingBox()).width).toBeLessThanOrEqual(390);
  expect((await save.boundingBox()).height).toBe(32);
  await page.screenshot({ path: "test-results/settings-mobile.png" });
});
