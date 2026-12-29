import { apiRequest, type ApiCallResult } from '../../../lib/api-client.ts';
import { API_ROUTES } from '../../../lib/routes.ts';
import { reauthOptions } from './providers-api.ts';

/** An environment variable. The server never returns its value. */
export interface EnvVar {
  name: string;
  updatedAt: string;
  usedBy: { id: string; name: string }[];
}

export async function fetchEnvVars(): Promise<ApiCallResult<EnvVar[]>> {
  return apiRequest<EnvVar[]>(API_ROUTES.providerEnv);
}

export async function createEnvVar(
  name: string,
  value: string,
  reauthPassword = ''
): Promise<ApiCallResult<EnvVar>> {
  return apiRequest<EnvVar>(API_ROUTES.providerEnv, {
    method: 'POST',
    body: { name, value },
    ...reauthOptions(reauthPassword)
  });
}

export async function updateEnvVar(
  name: string,
  value: string,
  reauthPassword = ''
): Promise<ApiCallResult<EnvVar>> {
  return apiRequest<EnvVar>(API_ROUTES.providerEnvByName(name), {
    method: 'PUT',
    body: { value },
    ...reauthOptions(reauthPassword)
  });
}

export async function deleteEnvVar(
  name: string,
  reauthPassword = ''
): Promise<ApiCallResult<unknown>> {
  return apiRequest(API_ROUTES.providerEnvByName(name), {
    method: 'DELETE',
    ...reauthOptions(reauthPassword)
  });
}
