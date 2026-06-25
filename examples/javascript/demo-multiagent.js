import { PocketTrace } from "./pockettrace.js";

const pockettrace = PocketTrace();

const result = await pockettrace.trace(
	"workflow.run",
	{
		input: { change: "src/parser.ts", goal: "review proposed parser patch" },
		attributes: { runtime: "node", workflow: "multiagent-demo" },
	},
	async () => {
		const plan = await pockettrace.span(
			"agent.planner",
			{ input: { files: ["src/parser.ts"] }, attributes: { role: "planner" } },
			async () => {
				await delay(5);
				const file = await pockettrace.span(
					"tool.read_file",
					{
						input: { path: "src/parser.ts" },
						attributes: { tool: "fs.readFile" },
					},
					async () => {
						await delay(3);
						return { path: "src/parser.ts", bytes: 1842 };
					},
				);

				return pockettrace.span(
					"patch.propose",
					{ input: { file }, attributes: { strategy: "minimal" } },
					async () => {
						await delay(4);
						return {
							patch: "guard empty input before parse",
							changed_lines: 6,
						};
					},
				);
			},
		);

		const review = await pockettrace.span(
			"agent.reviewer",
			{ input: { patch: plan.patch }, attributes: { role: "reviewer" } },
			async () => {
				await delay(6);
				return { findings: [], accepted: true };
			},
		);

		return { plan, review };
	},
);

const snapshot = await pockettrace.flush();
console.log(
	`flushed ${snapshot.traces.length} trace, ${snapshot.spans.length} spans`,
);
console.log(`trace_id=${snapshot.traces[0].id}`);
console.log(JSON.stringify(result, null, 2));

function delay(ms) {
	return new Promise((resolve) => setTimeout(resolve, ms));
}
