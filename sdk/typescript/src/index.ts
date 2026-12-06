import { randomUUID } from "node:crypto";
import { request } from "node:http";

export type Status = "ok" | "failed";
export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
export type Payload = { input?: Json; output?: Json; attributes?: Json; error?: Json };

const LIMIT = 1024 * 1024;
const newId = () => randomUUID();
const now = () => process.hrtime.bigint();
type Fields = { id: string; name: string; app?: string; trace_id?: string; parent_span_id?: string };
class Run {
  readonly started = now();
  finished?: string;
  constructor(readonly fields: Fields) {}

  finish(status: Status, { input, output, attributes, error }: Payload) {
    if (this.finished !== undefined) throw new Error("run is already finished");
    if (status !== "ok" && status !== "failed") throw new Error("status must be ok or failed");
    const fields = {
      ...this.fields, input, output, attributes, error, status,
      duration_ms: Number((now() - this.started) / 1_000_000n),
    };
    let encoded: string;
    try {
      encoded = JSON.stringify(fields, (_key, value: unknown): unknown => {
        if (typeof value === "number" && !Number.isFinite(value)) throw new TypeError();
        return value;
      });
    } catch {
      throw new Error("value is not serializable as JSON");
    }
    this.finished = encoded;
  }
}

declare const spanBrand: unique symbol;
export type SpanId = string & { readonly [spanBrand]: true };

export class Trace {
  readonly #run: Run;
  readonly #spans = new Map<SpanId, Run>();

  constructor(name: string, app = "") {
    this.#run = new Run({ id: newId(), name, app });
  }

  get id(): string {
    return this.#run.fields.id;
  }

  /** Runs callback in a span and returns a promise for its result. */
  async withSpan<T>(name: string, fn: (id: SpanId) => T | Promise<T>, parent?: SpanId): Promise<T> {
    const id = this.span(name, parent);
    const span = this.#spans.get(id)!;
    try {
      const result = await fn(id);
      if (span.finished === undefined) span.finish("ok", {});
      return result;
    } catch (error) {
      if (span.finished === undefined) span.finish("failed", { error: { type: this.#errorType(error) } });
      throw error;
    }
  }

  /** Runs callback and closes the trace, capturing failures from open spans. */
  async run<T>(fn: (trace: Trace) => T | Promise<T>): Promise<T> {
    let result: T;
    try {
      result = await fn(this);
    } catch (error) {
      this.#finishOpenSpans(error);
      if (this.#run.finished === undefined) {
        this.#run.finish("failed", { error: { type: this.#errorType(error) } });
      }
      throw error;
    }
    if (this.#run.finished === undefined) this.finish("ok");
    return result;
  }

  #errorType(error: unknown): string {
    return error instanceof Error ? error.constructor.name : typeof error;
  }

  #finishOpenSpans(error: unknown): void {
    const payload = { error: { type: this.#errorType(error) } };
    for (const span of this.#spans.values()) {
      if (span.finished === undefined) span.finish("failed", payload);
    }
  }

  span(name: string, parent?: SpanId): SpanId {
    if (this.#run.finished !== undefined) throw new Error("trace is already finished");
    if (parent !== undefined) {
      const run = this.#spans.get(parent);
      if (!run || run.finished !== undefined) throw new Error("parent must be an open span of this trace");
    }
    const id = newId() as SpanId;
    this.#spans.set(id, new Run({ id, name, trace_id: this.id, parent_span_id: parent }));
    return id;
  }

  finishSpan(id: SpanId, status: Status, payload: Payload = {}): void {
    const span = this.#spans.get(id);
    if (!span) throw new Error("span does not belong to this trace");
    span.finish(status, payload);
  }

  finish(status: Status, payload: Payload = {}): void {
    for (const span of this.#spans.values()) {
      if (span.finished === undefined) throw new Error("trace has unfinished spans");
    }
    this.#run.finish(status, payload);
  }

  snapshot(): string {
    if (this.#run.finished === undefined) throw new Error("finish the trace before creating a snapshot");
    const spans = [...this.#spans.values()].map(span => span.finished);
    const bytes = spans.reduce((sum, span) => sum + Buffer.byteLength(span!), Buffer.byteLength(this.#run.finished));
    if (bytes > LIMIT) throw new Error("snapshot exceeds the 1 MiB limit");
    const body = `{"schema_version":1,"traces":[${this.#run.finished}],"spans":[${spans.join(",")}]}`;
    if (Buffer.byteLength(body) > LIMIT) throw new Error("snapshot exceeds the 1 MiB limit");
    return body;
  }
}

export async function send(snapshot: string, port = 4319): Promise<void> {
  if (!Number.isInteger(port) || port < 1 || port > 65535) throw new Error("invalid PocketTrace port");
  const size = Buffer.byteLength(snapshot);
  if (size > LIMIT) throw new Error("snapshot exceeds the 1 MiB limit");
  return new Promise((resolve, reject) => {
    const req = request({
      hostname: "127.0.0.1", port, path: "/api/snapshots", method: "POST", agent: false,
      headers: { "Content-Type": "application/json", "Content-Length": size, Connection: "close" },
    });
    const deadline = setTimeout(() => req.destroy(new Error("PocketTrace request timed out")), 2000);
    req.once("close", () => clearTimeout(deadline));
    req.once("error", () => reject(new Error("PocketTrace request failed")));
    req.once("response", response => {
      const status = response.statusCode;
      if (status === 200) {
        response.destroy();
        resolve();
        return;
      }
      let body = Buffer.alloc(0);
      let settled = false;
      const finish = () => {
        if (settled) return;
        settled = true;
        response.destroy();
        const reason = body.toString("utf8").replace(/[\u0000-\u001f\u007f-\u009f]/g, " ").trim().slice(0, 200);
        const message = `PocketTrace returned HTTP ${status}`;
        reject(new Error(reason ? `${message}: ${reason}` : message));
      };
      response.on("data", chunk => {
        const remaining = 512 - body.length;
        if (remaining > 0) body = Buffer.concat([body, chunk.subarray(0, remaining)]);
        if (body.length === 512) finish();
      });
      response.once("end", finish);
      response.once("error", () => {
        if (settled) return;
        settled = true;
        reject(new Error("PocketTrace request failed"));
      });
    });
    req.end(snapshot);
  });
}
