import { renderToStaticMarkup } from "react-dom/server";
import { View, money } from "./View";
const html = renderToStaticMarkup(<View />);
if (
  !html.includes("Allocation") ||
  !html.includes("Item name") ||
  money(1201) !== "12.01" ||
  html.indexOf("Line items") < html.indexOf("Allocation") !== __FIRST__
)
  throw Error("Missing bill controls");
