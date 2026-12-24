import { view, update } from "./app.mjs";
self.onmessage = ({ data: { state, action } }) => {
  const next = action === null ? state : update(state, action);
  self.postMessage({ state: next, screen: view(structuredClone(next)) });
};
