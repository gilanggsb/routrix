import type { RequestDetailItem } from '../../../lib/api-client';

export interface RequestDetailBlocks {
  requestedModel: string | null;
  resolvedModel: string | null;
  providerDisconnected: boolean | null;
  responseStatus: number;
  errorBodyText: string | null;
  requestHeaders: Array<[string, string]>;
  responseHeaders: Array<[string, string]>;
  providerSummary: string;
  requestSummary: string;
  responseSummary: string;
  providerData: unknown;
  requestData: unknown;
  responseData: unknown;
  rawJson: string;
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return value && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function extractHeaderPairs(value: unknown): Array<[string, string]> {
  const rec = asRecord(value);
  if (!rec) return [];
  return Object.entries(rec)
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([key, val]) => [
      key,
      typeof val === 'string' ? val : Array.isArray(val) ? val.join(', ') : JSON.stringify(val)
    ]);
}

function formatBodyValue(value: unknown): string | null {
  if (value === undefined || value === null) return null;
  if (typeof value === 'string') {
    const trimmed = value.trim();
    return trimmed.length > 0 ? trimmed : null;
  }
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}

/** Extract collapsible Provider, Request, Response, and Raw JSON blocks from a RequestDetailItem. */
export function extractRequestDetailBlocks(detail: RequestDetailItem): RequestDetailBlocks {
  const data = asRecord(detail.data) ?? {};
  const providerObj = asRecord(data.provider);
  const requestObj = asRecord(data.request);
  const responseObj = asRecord(providerObj?.response) ?? asRecord(data.response);

  const rawReqModel = typeof requestObj?.requestedModel === 'string' ? requestObj.requestedModel : null;
  const requestedModel = rawReqModel && rawReqModel !== detail.model ? rawReqModel : null;
  const resolvedModel = typeof requestObj?.resolvedModel === 'string'
    ? requestObj.resolvedModel
    : detail.model ?? null;

  const providerDisconnected = typeof responseObj?.disconnected === 'boolean'
    ? responseObj.disconnected
    : null;
  const responseStatus = typeof responseObj?.status === 'number' ? responseObj.status : detail.status;
  const errorBodyText = formatBodyValue(responseObj?.body);
  const requestHeaders = extractHeaderPairs(requestObj?.headers);
  const responseHeaders = extractHeaderPairs(responseObj?.headers);

  const providerParts = [detail.provider || 'No provider'];
  if (providerDisconnected === true) providerParts.push('Disconnected');
  else if (providerDisconnected === false) providerParts.push('Connected');
  else providerParts.push(`HTTP ${responseStatus}`);

  const requestParts: string[] = [];
  if (requestedModel && resolvedModel) requestParts.push(`${requestedModel} → ${resolvedModel}`);
  else if (resolvedModel) requestParts.push(resolvedModel);
  requestParts.push(`${requestHeaders.length} headers`);

  const responseParts = [`HTTP ${responseStatus}`, `${responseHeaders.length} headers`];
  if (errorBodyText) responseParts.push('Error body captured');

  return {
    requestedModel,
    resolvedModel,
    providerDisconnected,
    responseStatus,
    errorBodyText,
    requestHeaders,
    responseHeaders,
    providerSummary: providerParts.join(' · '),
    requestSummary: requestParts.join(' · '),
    responseSummary: responseParts.join(' · '),
    providerData: providerObj ?? (detail.provider ? { id: detail.provider } : null),
    requestData: requestObj,
    responseData: responseObj,
    rawJson: JSON.stringify(detail.data ?? {}, null, 2)
  };
}
