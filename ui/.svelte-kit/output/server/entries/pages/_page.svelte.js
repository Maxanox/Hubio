import { a as stringify, l as escape_html, r as ensure_array_like, s as attr, t as attr_class } from "../../chunks/server.js";
import "../../chunks/index-server.js";
// src/lib/core.ts
var CoreError = class extends Error {};
async function call(method, params) {
	const query = params === void 0 ? "" : "?params=" + encodeURIComponent(JSON.stringify(params));
	const body = await (await fetch("hubio://core/" + method + query)).json();
	if (!body.ok) throw new CoreError(body.error ?? "erreur inconnue");
	return body.result;
}
var core = {
	ping: () => call("ping"),
	listComponents: () => call("list_components"),
	createTask: (description, budget, agent) => call("create_task", agent ? {
		description,
		budget,
		agent
	} : {
		description,
		budget
	}),
	cancelTask: (task) => call("cancel_task", { task }),
	listTasks: () => call("list_tasks"),
	listPending: () => call("list_pending"),
	resolve: (request, approve) => call("resolve", {
		request,
		approve
	}),
	auditTail: (limit) => call("audit_tail", { limit })
};
// src/lib/components/Tasks.svelte
function Tasks($$renderer, $$props) {
	$$renderer.component(($$renderer) => {
		let { tasks, agents, onchange } = $$props;
		let description = "";
		let budget = 20;
		let agent = "";
		$$renderer.push(`<section><h2>Tâches</h2> <form><input${attr("value", description)} placeholder="Ranger mes téléchargements" required=""/> <input${attr("value", budget)} type="number" min="1" title="Budget d'actions" class="budget svelte-16jhj7i"/> `);
		$$renderer.select({ value: agent }, ($$renderer) => {
			$$renderer.option({ value: "" }, ($$renderer) => {
				$$renderer.push(`(sans agent)`);
			});
			$$renderer.push(`<!--[-->`);
			const each_array = ensure_array_like(agents);
			for (let $$index = 0, $$length = each_array.length; $$index < $$length; $$index++) {
				let a = each_array[$$index];
				$$renderer.option({ value: a.id }, ($$renderer) => {
					$$renderer.push(`${escape_html(a.name)}`);
				});
			}
			$$renderer.push(`<!--]-->`);
		});
		$$renderer.push(` <button>Créer</button></form> `);
		$$renderer.push("<!--[-1-->");
		$$renderer.push(`<!--]--> <ul><!--[-->`);
		const each_array_1 = ensure_array_like(tasks);
		for (let $$index_1 = 0, $$length = each_array_1.length; $$index_1 < $$length; $$index_1++) {
			let t = each_array_1[$$index_1];
			$$renderer.push(`<li>`);
			if (t.state === "running") $$renderer.push(`<!--[0--><button>Arrêter</button>`);
			else $$renderer.push("<!--[-1-->");
			$$renderer.push(`<!--]--> #${escape_html(t.id)} ${escape_html(t.description)}${escape_html(t.agent ? ` → ${t.agent}` : "")} <span${attr_class(`state ${stringify(t.state)}`, "svelte-16jhj7i")}>(${escape_html(t.used)}/${escape_html(t.budget)}, ${escape_html(t.state)})</span></li>`);
		}
		$$renderer.push(`<!--]--></ul></section>`);
	});
}
// src/lib/components/Pending.svelte
function Pending($$renderer, $$props) {
	$$renderer.component(($$renderer) => {
		let { pending, onchange } = $$props;
		$$renderer.push(`<section><h2>À approuver</h2> `);
		if (pending.length === 0) $$renderer.push(`<!--[0--><p class="empty svelte-1xqkjr">Rien en attente.</p>`);
		else $$renderer.push("<!--[-1-->");
		$$renderer.push(`<!--]--> <ul><!--[-->`);
		const each_array = ensure_array_like(pending);
		for (let $$index = 0, $$length = each_array.length; $$index < $$length; $$index++) {
			let p = each_array[$$index];
			$$renderer.push(`<li><button>Autoriser</button> <button>Refuser</button> ${escape_html(p.component)} : ${escape_html(p.reason)} <code class="svelte-1xqkjr">${escape_html(p.capability)}</code></li>`);
		}
		$$renderer.push(`<!--]--></ul></section>`);
	});
}
// src/lib/components/Audit.svelte
function Audit($$renderer, $$props) {
	let { entries } = $$props;
	function describe(e) {
		const { type, ...rest } = e.event;
		return `${type} ${JSON.stringify(rest)}`;
	}
	$$renderer.push(`<section class="audit svelte-rbqwnz"><h2>Journal d'audit</h2> <ul class="svelte-rbqwnz"><!--[-->`);
	const each_array = ensure_array_like(entries);
	for (let $$index = 0, $$length = each_array.length; $$index < $$length; $$index++) {
		let e = each_array[$$index];
		$$renderer.push(`<li><span class="seq svelte-rbqwnz">${escape_html(e.seq)}</span> <strong>${escape_html(e.actor)}</strong> ${escape_html(describe(e))}</li>`);
	}
	$$renderer.push(`<!--]--></ul></section>`);
}
// src/routes/+page.svelte
function _page($$renderer, $$props) {
	$$renderer.component(($$renderer) => {
		let status = "…";
		let tasks = [];
		let agents = [];
		let pending = [];
		let audit = [];
		async function refresh() {
			try {
				status = `cœur ${(await core.ping()).version}`;
				[tasks, pending, audit] = await Promise.all([
					core.listTasks(),
					core.listPending(),
					core.auditTail(30)
				]);
			} catch (e) {
				status = `erreur : ${e.message}`;
			}
		}
		$$renderer.push(`<main class="svelte-1uha8ag"><h1 class="svelte-1uha8ag">Hubio <small>${escape_html(status)}</small></h1> `);
		Tasks($$renderer, {
			tasks,
			agents,
			onchange: refresh
		});
		$$renderer.push(`<!----> `);
		Pending($$renderer, {
			pending,
			onchange: refresh
		});
		$$renderer.push(`<!----> `);
		Audit($$renderer, { entries: audit });
		$$renderer.push(`<!----></main>`);
	});
}
export { _page as default };

//# sourceMappingURL=_page.svelte.js.map