// Data block schema: {trace:{id,app,name,status,state,duration_ms,error,input,output,attributes},spans:[{name,status,state,parent,orphan,duration_ms,input,output,attributes,error,id}]}
export function layout(spans) {
  const children = Array.from({length: spans.length + 1}, () => []);
  spans.forEach((span, i) => children[span.parent == null ? 0 : span.parent + 1].push(i + 1));
  const positions = Array(children.length);
  let row = 0;
  const stack = [{node: 0, depth: 0, exit: false}];
  while (stack.length) {
    const item = stack.pop();
    if (!item.exit) {
      stack.push({...item, exit: true});
      for (let i = children[item.node].length - 1; i >= 0; i--) stack.push({node: children[item.node][i], depth: item.depth + 1, exit: false});
    } else {
      const kids = children[item.node];
      const y = kids.length ? (positions[kids[0]].y + positions[kids[kids.length - 1]].y) / 2 : row++;
      positions[item.node] = {x: item.depth * 280, y: y * 72};
    }
  }
  return positions;
}
export function failureOrigins(spans) {
  const failedChild = new Set();
  spans.forEach((span, i) => { if (span.state === 'failed' && span.parent != null && spans[span.parent]?.state === 'failed') failedChild.add(span.parent); });
  return spans.map((span, i) => span.state === 'failed' && !failedChild.has(i) ? i : -1).filter(i => i >= 0);
}
export function clampZoom(value) { return Math.max(.25, Math.min(2, value)); }
if (typeof document !== 'undefined') {
  const data = JSON.parse(document.getElementById('graph-data').textContent);
  const root = document.getElementById('graph');
  root.textContent = '';
  const heading = document.createElement('h1'); heading.textContent = data.trace.name; root.append(heading);
  const canvas = document.createElement('section'); canvas.className = 'graph-canvas'; canvas.setAttribute('role', 'tree'); root.append(canvas);
  const positions = layout(data.spans);
  const nodes = [{name:data.trace.name,status:data.trace.status,duration:data.trace.duration}, ...data.spans];
  nodes.forEach((node, i) => { const card = document.createElement('button'); card.className = 'graph-card'; card.setAttribute('role','treeitem'); card.textContent = `${node.name} · ${node.status} · ${node.duration} ms`; card.style.transform = `translate(${positions[i].x}px, ${positions[i].y}px)`; canvas.append(card); });
}
