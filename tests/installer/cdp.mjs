// Calls one Tauri command inside the running CNSArch window through the WebView2 debug port
// and prints the JSON result. Used only by uninstall-reset.ps1 on a throwaway CI runner.
// Usage: node cdp.mjs <port> <command> [json-args]
const [port, command, rawArgs] = process.argv.slice(2);
const args = rawArgs ? JSON.parse(rawArgs) : {};

async function pageSocket() {
  for (let attempt = 0; attempt < 120; attempt++) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      const page = list.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
      if (page) return page.webSocketDebuggerUrl;
    } catch { /* not up yet */ }
    await new Promise((r) => setTimeout(r, 1000));
  }
  throw new Error("WebView2 debug port never came up");
}

function evaluate(url, expression) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url);
    ws.onopen = () => ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression, awaitPromise: true, returnByValue: true } }));
    ws.onmessage = (event) => {
      const message = JSON.parse(event.data);
      if (message.id !== 1) return;
      ws.close();
      const result = message.result;
      if (result?.exceptionDetails) reject(new Error(JSON.stringify(result.exceptionDetails)));
      else resolve(result?.result?.value);
    };
    ws.onerror = (e) => reject(new Error(String(e.message || e)));
  });
}

const url = await pageSocket();
// Wait until the page has loaded the Tauri bridge.
let value;
for (let attempt = 0; attempt < 60; attempt++) {
  try {
    value = await evaluate(url, `(async () => {
      if (!window.__TAURI_INTERNALS__) throw new Error("no bridge yet");
      return JSON.stringify(await window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)}));
    })()`);
    break;
  } catch (error) {
    if (attempt === 59) throw error;
    await new Promise((r) => setTimeout(r, 1000));
  }
}
console.log(value);
