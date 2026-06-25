/**
 * @typedef {null | boolean | number | string | Json[] | { [key: string]: Json }} Json
 * @typedef {{ input?: Json, output?: Json, attributes?: Json, error?: Json }} Payload
 * @typedef {{ id: string, name: string, duration_ms: number, status: string } & Payload} Trace
 * @typedef {{ id: string, trace_id: string, parent_span_id: string | null, name: string, duration_ms: number, status: string } & Payload} Span
 */

/**
 * @param {string} [baseUrl]
 */
export function PocketTrace(baseUrl = "http://127.0.0.1:4319") {
	return new PocketTraceClient(baseUrl);
}

class PocketTraceClient {
	/** @param {string} baseUrl */
	constructor(baseUrl) {
		this.baseUrl = baseUrl.replace(/\/$/, "");
		/** @type {Trace[]} */
		this.traces = [];
		/** @type {Span[]} */
		this.spans = [];
		/** @type {{ traceId: string, spanId?: string }[]} */
		this.stack = [];
		this.nextId = 1;
	}

	/**
	 * @template T
	 * @param {string} name
	 * @param {Payload | (() => T | Promise<T>)} options
	 * @param {() => T | Promise<T>} [fn]
	 * @returns {Promise<T>}
	 */
	async trace(name, options, fn) {
		const payload = typeof options === "function" ? {} : (options ?? {});
		const run = typeof options === "function" ? options : fn;
		if (!run) throw new Error("trace requires a callback");

		const trace = withPayload(
			{
				id: `trace_${this.nextId++}`,
				name,
				duration_ms: 0,
				status: "ok",
			},
			payload,
		);
		this.traces.push(trace);
		this.stack.push({ traceId: trace.id });
		const start = performance.now();
		try {
			const output = await run();
			trace.duration_ms = elapsed(start);
			if (trace.output === undefined && output !== undefined)
				trace.output = jsonish(output);
			return output;
		} catch (error) {
			trace.duration_ms = elapsed(start);
			trace.status = "failed";
			if (trace.error === undefined) trace.error = errorPayload(error);
			throw error;
		} finally {
			this.stack.pop();
		}
	}

	/**
	 * @template T
	 * @param {string} name
	 * @param {Payload | (() => T | Promise<T>)} options
	 * @param {() => T | Promise<T>} [fn]
	 * @returns {Promise<T>}
	 */
	async span(name, options, fn) {
		const current = this.stack.at(-1);
		if (!current) throw new Error("span requires an active trace");

		const payload = typeof options === "function" ? {} : (options ?? {});
		const run = typeof options === "function" ? options : fn;
		if (!run) throw new Error("span requires a callback");

		const span = withPayload(
			{
				id: `span_${this.nextId++}`,
				trace_id: current.traceId,
				parent_span_id: current.spanId ?? null,
				name,
				duration_ms: 0,
				status: "ok",
			},
			payload,
		);
		this.spans.push(span);
		this.stack.push({ traceId: current.traceId, spanId: span.id });
		const start = performance.now();
		try {
			const output = await run();
			span.duration_ms = elapsed(start);
			if (span.output === undefined && output !== undefined)
				span.output = jsonish(output);
			return output;
		} catch (error) {
			span.duration_ms = elapsed(start);
			span.status = "failed";
			if (span.error === undefined) span.error = errorPayload(error);
			throw error;
		} finally {
			this.stack.pop();
		}
	}

	async flush() {
		const response = await fetch(`${this.baseUrl}/api/snapshots`, {
			method: "POST",
			headers: { "Content-Type": "application/json" },
			body: JSON.stringify({ traces: this.traces, spans: this.spans }),
		});
		if (!response.ok)
			throw new Error(`PocketTrace flush failed: ${response.status}`);
		return { traces: this.traces, spans: this.spans };
	}
}

function elapsed(start) {
	return Math.max(0, Math.round(performance.now() - start));
}

function withPayload(record, payload) {
	for (const key of ["input", "output", "attributes", "error"]) {
		if (payload[key] !== undefined) record[key] = jsonish(payload[key]);
	}
	return record;
}

function jsonish(value) {
	if (value === undefined) return undefined;
	return JSON.parse(JSON.stringify(value));
}

function errorPayload(error) {
	return error instanceof Error
		? { name: error.name, message: error.message }
		: { message: String(error) };
}
