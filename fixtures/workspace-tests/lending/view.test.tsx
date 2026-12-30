import { renderToStaticMarkup } from "react-dom/server";
import { App } from "./main";
const html = renderToStaticMarkup(<App />);
if (!html.includes("disabled") || !html.includes(">List tool</button>"))
  throw Error("Initial action should wait for storage");
