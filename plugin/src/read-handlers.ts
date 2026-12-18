import { handleReadDocumentRequest } from "./read-document";
import { handleReadStyleRequest } from "./read-styles";
import { handleReadExportRequest } from "./read-export";
import { handleReadCommentsRequest } from "./read-comments";

export const handleReadRequest = async (request: any) =>
  (await handleReadDocumentRequest(request)) ??
  (await handleReadStyleRequest(request)) ??
  (await handleReadExportRequest(request)) ??
  (await handleReadCommentsRequest(request));
