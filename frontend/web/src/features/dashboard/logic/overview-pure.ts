export function configurationChecklist(providers: number | null, keys: number | null) {
  if (providers === null || keys === null || (providers > 0 && keys > 0)) return null;
  return { providers: providers === 0, keys: keys === 0 };
}

export async function copyApiPath(value: string, clipboard: Pick<Clipboard, 'writeText'> | undefined): Promise<boolean> {
  if (!clipboard) return false;
  try {
    await clipboard.writeText(value);
    return true;
  } catch {
    return false;
  }
}
