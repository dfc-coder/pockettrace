import { Trace, send } from "./dist/index.js";

const [port, name] = process.argv.slice(2);
const trace = new Trace(name, "typescript");
const parent = trace.span("demo.parent_step");
const child = trace.span("demo.failed_step", parent);
trace.finishSpan(child, "failed", { error: { message: "synthetic failure" } });
trace.finishSpan(parent, "failed");
trace.finish("failed");
await send(trace.snapshot(), Number(port));
console.log(trace.id);
