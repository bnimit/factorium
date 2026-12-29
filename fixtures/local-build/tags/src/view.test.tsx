import { renderToStaticMarkup } from "react-dom/server";
import { View } from "./View";
const html = renderToStaticMarkup(<View />);
if (
  !html.includes("Recent days") ||
  !html.includes("Tag (optional)") ||
  !html.includes("Good") ||
  !html.includes("Save mood") ||
  html.indexOf("How did") < html.indexOf("Recent days") !== __FIRST__
)
  throw Error("Missing journal controls");
