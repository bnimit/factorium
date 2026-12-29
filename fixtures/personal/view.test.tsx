import { renderToStaticMarkup } from "react-dom/server";
import { View } from "./View";
const html = renderToStaticMarkup(<View />);
if (!html.includes('type="submit"') || !html.includes('type="search"'))
  throw Error("The app needs a form and record search.");
