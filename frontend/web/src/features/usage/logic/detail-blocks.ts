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
  responseRows: ResponseSummaryRow[] | null;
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

const DASH = '—';

function numOrNull(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

function fmtNum(value: unknown): string {
  const n = numOrNull(value);
  return n === null ? DASH : String(n);
}

export interface ResponseSummaryRow {
  label: string;
  value: string;
}

/** Parse data.response and data.privacy.restore into display rows. Returns null when neither exists (old rows). */
export function extractResponseSummary(data: unknown): ResponseSummaryRow[] | null {
  const root = asRecord(data);
  const response = asRecord(root?.response);
  const restore = asRecord(asRecord(root?.privacy)?.restore);
  const hasResponse = response !== null && ('latencyMs' in response || 'usage' in response || 'stream' in response || 'finishReason' in response);
  if (!hasResponse && !restore) return null;

  const rows: ResponseSummaryRow[] = [];
  if (hasResponse && response) {
    const status = numOrNull(response.status);
    rows.push({ label: 'Status', value: status === null ? DASH : `HTTP ${status}` });
    rows.push({
      label: 'Finish reason',
      value: typeof response.finishReason === 'string' && response.finishReason ? response.finishReason : DASH
    });
    const usage = asRecord(response.usage);
    rows.push({
      label: 'Tokens',
      value: usage
        ? `${fmtNum(usage.prompt)} / ${fmtNum(usage.completion)} / ${fmtNum(usage.cached)}`
        : DASH
    });
    const latency = numOrNull(response.latencyMs);
    const firstByte = numOrNull(response.firstByteMs);
    const isStream = typeof response.stream === 'boolean' ? response.stream : null;
    let latencyText = latency === null ? DASH : `${latency} ms`;
    if (isStream === true && firstByte !== null) latencyText += ` · first byte ${firstByte} ms`;
    rows.push({ label: 'Latency', value: latencyText });
    rows.push({ label: 'Stream', value: isStream === null ? DASH : isStream ? 'yes' : 'no' });
  }
  if (restore) {
    rows.push({
      label: 'Restore',
      value: `${fmtNum(restore.restored)} restored / ${fmtNum(restore.unresolved)} unresolved / ${fmtNum(restore.restoreInvalid)} invalid`
    });
  }
  return rows;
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
    rawJson: JSON.stringify(detail.data ?? {}, null, 2),
    responseRows: extractResponseSummary(detail.data)
  };
}
