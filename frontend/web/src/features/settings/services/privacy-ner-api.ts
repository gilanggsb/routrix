import { apiRequest, type ApiCallResult } from '../../../lib/api-client';
import { API_ROUTES } from '../../../lib/routes';
import { parseNerStatus, type NerStatusResponse } from '../../privacy/logic/ner-format';

function decodeStatus(res: ApiCallResult<unknown>): ApiCallResult<NerStatusResponse> {
  if (!res.ok) return res;
  const parsed = parseNerStatus(res.data);
  if (!parsed) {
    return { ok: false, status: res.status, error: 'Unexpected NER status response from server.' };
  }
  return { ok: true, status: res.status, data: parsed };
}

export async function fetchNerStatus(): Promise<ApiCallResult<NerStatusResponse>> {
  const res = await apiRequest<unknown>(API_ROUTES.privacyNer, { method: 'GET' });
  return decodeStatus(res);
}

export async function startNerDownload(): Promise<ApiCallResult<NerStatusResponse>> {
  const res = await apiRequest<unknown>(API_ROUTES.privacyNer, {
    method: 'POST',
    body: { confirm: true }
  });
  return decodeStatus(res);
}

/** Cancels a running download, or removes the installed model when idle. */
export async function deleteNerModel(): Promise<ApiCallResult<NerStatusResponse>> {
  const res = await apiRequest<unknown>(API_ROUTES.privacyNer, { method: 'DELETE' });
  return decodeStatus(res);
}
