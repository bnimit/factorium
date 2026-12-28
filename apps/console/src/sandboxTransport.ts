// Keep legacy records ambiguous. A missing status cannot identify the phase.
export const transportIssues: Record<string, string> = {
  timeout: "The request timed out. The stage is unknown for this older record.",
  connect_timeout:
    "Connection timed out during setup. Check your network and provider availability.",
  connection:
    "Could not connect to the provider. Check your network and provider availability.",
  response_timeout:
    "Timed out waiting for response headers. The provider may still have processed the request.",
  body_timeout:
    "Timed out reading the response body. The provider replied, but the result is incomplete.",
  workflow_timeout:
    "The workflow call deadline expired. The last network stage is unknown.",
  transport: "The connection ended before a complete reply arrived.",
};
