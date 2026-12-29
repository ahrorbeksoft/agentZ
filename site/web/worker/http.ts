// What the Worker's endpoints share: reading a JSON request and answering one.

export function nowSecs(): number {
  return Math.floor(Date.now() / 1000);
}

export function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
    },
  });
}

export function errorResponse(
  status: number,
  message: string,
  extra?: Record<string, unknown>
): Response {
  return jsonResponse({ error: message, ...extra }, status);
}

export async function readJson<T>(request: Request): Promise<T | null> {
  try {
    return (await request.json()) as T;
  } catch {
    return null;
  }
}
