import { createServer } from "node:http";
import { once } from "node:events";
import assert from "node:assert/strict";
import test from "node:test";

import { Trace, send } from "../dist/index.js";

test("closed snapshots preserve nested spans", () => {
  const trace = new Trace("example");
  const root = trace.span("parent");
  assert.throws(() => new Trace("other").span("bad", root));
  const child = trace.span("child", root);
  assert.throws(() => trace.finish("ok"));
  trace.finishSpan(child, "failed", { error: { message: "synthetic" } });
  trace.finishSpan(root, "ok");
  trace.finish("failed");
  assert.throws(() => trace.finishSpan(child, "ok"));
  const raw = trace.snapshot();
  assert.equal(raw, trace.snapshot());
  const doc = JSON.parse(raw);
  assert.equal(doc.spans[1].parent_span_id, doc.spans[0].id);
  assert.equal(doc.spans[1].error.message, "synthetic");
  assert.equal(doc.traces[0].status, "failed");
});

test("withSpan captures async failures, preserves original error, and omits messages", async () => {
  const trace = new Trace("withSpan async");
  const error = new Error("SECRET_MSG_91ac");
  await assert.rejects(trace.withSpan("step", async () => { throw error; }), caught => caught === error);
  trace.finish("ok");
  const snapshot = trace.snapshot();
  const doc = JSON.parse(snapshot);
  assert.equal(doc.spans[0].status, "failed");
  assert.deepEqual(doc.spans[0].error, { type: "Error" });
  assert.match(snapshot, /Error/);
  assert.ok(!snapshot.includes("SECRET_MSG_91ac"));
});

test("withSpan handles sync throws, passthrough, and caller-finished spans", async () => {
  const trace = new Trace("withSpan sync");
  const marker = { safe: "payload" };
  const value = await trace.withSpan("value", id => {
    trace.finishSpan(id, "failed", { error: marker });
    return 42;
  });
  assert.equal(value, 42);
  await assert.rejects(trace.withSpan("sync failure", () => { throw "sync failure"; }), error => error === "sync failure");
  trace.finish("ok");
  const doc = JSON.parse(trace.snapshot());
  assert.deepEqual(doc.spans[0].error, marker);
  assert.equal(doc.spans[1].error.type, "string");
});

test("run fails open spans and trace on exception, but normal completion stays strict", async () => {
  const trace = new Trace("run failure");
  const error = new TypeError("SECRET_RUN_91ac");
  await assert.rejects(trace.run(() => { trace.span("open"); throw error; }), caught => caught === error);
  const snapshot = trace.snapshot();
  const doc = JSON.parse(snapshot);
  assert.equal(doc.spans[0].status, "failed");
  assert.deepEqual(doc.spans[0].error, { type: "TypeError" });
  assert.equal(doc.traces[0].status, "failed");
  assert.ok(!snapshot.includes("SECRET_RUN_91ac"));

  const strict = new Trace("run strict");
  await assert.rejects(strict.run(() => { strict.span("unfinished"); }), /trace has unfinished spans/);
  // Normal path: the trace is left unfinished and the open span is not marked failed.
  assert.throws(() => strict.snapshot());
});

test("withSpan finishes ok by itself, links parents, and run finishes the trace ok", async () => {
  const trace = new Trace("scoped ok");
  await trace.run(async t => {
    await t.withSpan("outer", async outer => {
      assert.equal(await t.withSpan("inner", () => "done", outer), "done");
    });
  });
  const doc = JSON.parse(trace.snapshot());
  assert.deepEqual(doc.spans.map(span => span.status), ["ok", "ok"]);
  assert.equal(doc.spans[1].parent_span_id, doc.spans[0].id);
  assert.equal(doc.traces[0].status, "ok");
});

test("send errors include bounded response reasons and preserve empty-body wording", async () => {
  const cases = [
    [400, "bad request: trace name is too long: max 200\n", "400", "trace name is too long"],
    [409, "conflict: conflicting trace id: abc\n", "409", "abc"],
    [400, "x".repeat(300), "400", "x".repeat(200)],
    [500, "", "500", "PocketTrace returned HTTP 500"],
  ];
  for (const [status, body, statusText, reason] of cases) {
    const server = createServer((request, response) => {
      request.resume();
      response.writeHead(status).end(body);
    });
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    try {
      await assert.rejects(send("{}", server.address().port), error => {
        assert.match(error.message, new RegExp(statusText));
        assert.ok(error.message.includes(reason));
        if (body.length === 300) assert.equal(error.message.split(": ").at(-1), "x".repeat(200));
        if (status === 500) assert.equal(error.message, "PocketTrace returned HTTP 500");
        return true;
      });
    } finally {
      await new Promise(resolve => server.close(resolve));
    }
  }
});

test("sends only to the local ingestion path without redirects", async () => {
  const calls = [];
  const server = createServer(async (request, response) => {
    let body = "";
    for await (const chunk of request) body += chunk;
    calls.push([request.url, body]);
    response.writeHead(calls.length === 1 ? 200 : 307, { Location: "/must-not-follow" }).end();
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const { port } = server.address();
  try {
    await send("{}", port);
    await assert.rejects(send("{}", port), /307/);
    await assert.rejects(send(" ".repeat(1024 * 1024 + 1), port), /limit/i);
    assert.deepEqual(calls, [["/api/snapshots", "{}"], ["/api/snapshots", "{}"]]);
  } finally {
    await new Promise(resolve => server.close(resolve));
  }
  await assert.rejects(send("{}", port), /request failed/i);
});
