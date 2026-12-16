export interface EventSourceHandlers {
  /** Handler for default (unnamed) `message` events. Receives the raw data string. */
  onMessage?: (data: string) => void;
  /** Handlers for named SSE events, keyed by event name. Receives the raw data string. */
  events?: Record<string, (data: string) => void>;
  onOpen?: () => void;
  onError?: () => void;
}

/** Open an SSE stream and return a function that closes it. No-op outside the browser. */
export function subscribeEventSource(url: string, handlers: EventSourceHandlers): () => void {
  if (typeof EventSource === 'undefined') return () => {};
  const source = new EventSource(url);
  if (handlers.onMessage) {
    const onMessage = handlers.onMessage;
    source.onmessage = (event) => onMessage(event.data);
  }
  for (const [name, handler] of Object.entries(handlers.events ?? {})) {
    source.addEventListener(name, (event) => handler((event as MessageEvent).data));
  }
  if (handlers.onOpen) source.onopen = () => handlers.onOpen?.();
  source.onerror = () => {
    handlers.onError?.();
  };
  return () => {
    source.close();
  };
}
