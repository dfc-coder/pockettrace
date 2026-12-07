// Pure graph logic stays usable from Node; browser rendering is guarded below.
const GRID_X = 280;
const GRID_Y = 72;
const CARD_LIMIT = 5000;

export function buildTree(data) {
  const source = data?.spans ?? [];
  const nodes = [{ name: data?.trace?.name ?? 'Trace', kind: 'trace', parent: null, children: [], sourceIndex: null, synthetic: false }];
  for (let i = 0; i < source.length; i++) {
    nodes.push({ ...source[i], parent: null, children: [], sourceIndex: i, synthetic: false });
  }

  for (let i = 0; i < source.length; i++) {
    const parent = source[i].parent;
    if (!source[i].orphan && parent == null) {
      nodes[0].children.push(i + 1);
      nodes[i + 1].parent = 0;
    } else if (!source[i].orphan && Number.isInteger(parent) && parent >= 0 && parent < source.length) {
      nodes[i + 1].parent = parent + 1;
      nodes[parent + 1].children.push(i + 1);
    }
  }

  const placed = new Uint8Array(nodes.length);
  const markReachable = start => {
    const stack = [start];
    while (stack.length) {
      const index = stack.pop();
      if (placed[index]) continue;
      placed[index] = 1;
      for (let i = nodes[index].children.length - 1; i >= 0; i--) stack.push(nodes[index].children[i]);
    }
  };
  markReachable(0);
  const orphanHeads = [];
  for (let i = 0; i < source.length; i++) if (!placed[i + 1] && source[i].orphan) orphanHeads.push(i + 1);
  if (orphanHeads.length || placed.some((value, index) => index > 0 && !value)) {
    const unattached = nodes.length;
    nodes.push({ name: 'Unattached', kind: 'unattached', parent: 0, children: [], sourceIndex: null, synthetic: true });
    nodes[0].children.push(unattached);
    for (const head of orphanHeads) {
      nodes[unattached].children.push(head);
      nodes[head].parent = unattached;
      markReachable(head);
    }
    const cycleHeads = [];
    for (let i = 1; i <= source.length; i++) {
      if (placed[i]) continue;
      cycleHeads.push(i);
      nodes[i].parent = unattached;
      markReachable(i);
    }
    for (const node of nodes) node.children = [];
    for (let i = 1; i < nodes.length; i++) nodes[nodes[i].parent].children.push(i);
    nodes[unattached].children = [...orphanHeads, ...cycleHeads];
  }
  return nodes;
}

function graphNodes(input) {
  if (!input.length) return [{ name: 'Trace', kind: 'trace', parent: null, children: [] }];
  if (input[0]?.kind === 'trace') return input;
  const nodes = [{ name: 'Trace', kind: 'trace', parent: null, children: [] }];
  for (let i = 0; i < input.length; i++) nodes.push({ ...input[i], parent: null, children: [] });
  for (let i = 0; i < input.length; i++) {
    const p = input[i].parent;
    const parent = p == null ? 0 : p + 1;
    nodes[i + 1].parent = parent;
    nodes[parent].children.push(i + 1);
  }
  return nodes;
}

export function layout(input) {
  const nodes = graphNodes(input);
  if (!nodes.length) return [];
  const positions = Array(nodes.length);
  let row = 0;
  const stack = [{ index: 0, depth: 0, exit: false }];
  while (stack.length) {
    const item = stack.pop();
    if (!item.exit) {
      stack.push({ ...item, exit: true });
      const children = nodes[item.index].children ?? [];
      for (let i = children.length - 1; i >= 0; i--) stack.push({ index: children[i], depth: item.depth + 1, exit: false });
    } else {
      const children = nodes[item.index].children ?? [];
      const y = children.length ? (positions[children[0]].y + positions[children[children.length - 1]].y) / 2 : row++ * GRID_Y;
      positions[item.index] = { x: item.depth * GRID_X, y };
    }
  }
  return positions;
}

export function failureOrigins(nodes) {
  const parentsWithFailedChild = new Set();
  for (let i = 1; i < nodes.length; i++) {
    if (nodes[i].state === 'failed' && nodes[i].parent != null && nodes[nodes[i].parent]?.state === 'failed') {
      parentsWithFailedChild.add(nodes[i].parent);
    }
  }
  const origins = [];
  for (let i = 1; i < nodes.length; i++) if (nodes[i].state === 'failed' && !parentsWithFailedChild.has(i)) origins.push(i);
  return origins;
}

export function failurePaths(nodes) {
  return failureOrigins(nodes).map(origin => {
    const path = [];
    for (let index = origin; index != null; index = nodes[index].parent) path.push(index);
    return path.reverse();
  });
}

function descendantCounts(nodes) {
  const counts = Array(nodes.length).fill(0);
  const stack = [{ index: 0, exit: false }];
  while (stack.length) {
    const item = stack.pop();
    if (!item.exit) {
      stack.push({ ...item, exit: true });
      for (const child of nodes[item.index].children ?? []) stack.push({ index: child, exit: false });
    } else {
      for (const child of nodes[item.index].children ?? []) counts[item.index] += counts[child] + 1;
    }
  }
  return counts;
}

function visibleNodes(nodes, expanded) {
  const visible = new Set([0]);
  const stack = [0];
  while (stack.length) {
    const parent = stack.pop();
    if (!expanded.has(parent)) continue;
    for (const child of nodes[parent].children ?? []) {
      visible.add(child);
      stack.push(child);
    }
  }
  return visible;
}

export function initialExpansion(nodes, { budget = 500 } = {}) {
  const limit = Math.min(CARD_LIMIT, Math.max(1, budget));
  const expanded = new Set();
  const visible = new Set([0]);
  for (const path of failurePaths(nodes)) {
    for (let i = 0; i < path.length - 1; i++) {
      const parent = path[i];
      const child = path[i + 1];
      if (!visible.has(parent) || visible.size >= limit) break;
      expanded.add(parent);
      for (const sibling of nodes[parent].children ?? []) {
        if (visible.size >= limit) break;
        visible.add(sibling);
      }
      if (!visible.has(child)) break;
    }
  }

  expanded.add(0);
  const queue = [...visible];
  for (let cursor = 0; cursor < queue.length; cursor++) {
    const index = queue[cursor];
    if (expanded.has(index)) continue;
    expanded.add(index);
    for (const child of nodes[index].children ?? []) {
      if (visible.size >= limit) break;
      if (!visible.has(child)) { visible.add(child); queue.push(child); }
    }
  }
  const counts = descendantCounts(nodes);
  const hiddenCounts = new Map();
  for (const index of visible) {
    if (!nodes[index].children?.length) continue;
    if (!expanded.has(index)) { hiddenCounts.set(index, counts[index]); continue; }
    let hidden = 0;
    const stack = [...nodes[index].children];
    while (stack.length) {
      const child = stack.pop();
      if (!visible.has(child)) hidden++;
      else stack.push(...(nodes[child].children ?? []));
    }
    if (hidden) hiddenCounts.set(index, hidden);
  }
  return { expanded, visible, hiddenCounts };
}

export function expand({ visibleCount, addedCount }) {
  const allowed = visibleCount + addedCount <= CARD_LIMIT;
  return { expanded: allowed, refused: !allowed };
}

export function nextFailure(nodes, origins, current, expanded, visibleLimit = CARD_LIMIT) {
  if (!origins.length) return { index: null, expanded: new Set(expanded), refused: false };
  const position = origins.indexOf(current);
  const index = origins[(position + 1 + origins.length) % origins.length];
  const nextExpanded = new Set(expanded);
  const path = [];
  for (let item = index; item != null; item = nodes[item].parent) path.push(item);
  for (const item of path.reverse().slice(0, -1)) nextExpanded.add(item);
  const visible = visibleNodes(nodes, nextExpanded);
  if (visible.size > Math.min(CARD_LIMIT, visibleLimit)) return { index: current, expanded: new Set(expanded), refused: true };
  return { index, expanded: nextExpanded, refused: false };
}

export function keyboardTarget(key, nodes, current, expanded, positions = layout(nodes)) {
  const children = nodes[current]?.children ?? [];
  if (key === 'ArrowRight') return children.length ? { index: children[0], action: expanded.has(current) ? 'move' : 'expand' } : { index: null, action: null };
  if (key === 'ArrowLeft') return { index: nodes[current]?.parent ?? null, action: 'move' };
  if (key === 'Home') return { index: 0, action: 'move' };
  if (key === 'Enter' || key === ' ') return { index: current, action: 'toggle' };
  if (key === 'Escape') return { index: current, action: 'close' };
  if (key.toLowerCase() === 'f') return { index: null, action: 'nextFailure' };
  if (key === 'ArrowUp' || key === 'ArrowDown') {
    const candidates = [];
    const visible = visibleNodes(nodes, expanded);
    for (let i = 0; i < nodes.length; i++) if (visible.has(i) && positions[i]?.x === positions[current]?.x) candidates.push(i);
    candidates.sort((a, b) => positions[a].y - positions[b].y);
    const at = candidates.indexOf(current);
    return { index: candidates[at + (key === 'ArrowUp' ? -1 : 1)] ?? null, action: 'move' };
  }
  return { index: null, action: null };
}

export function clampZoom(value) { return Math.max(.25, Math.min(2, value)); }

export function zoomAroundPoint({ scale, x, y }, point, nextScale) {
  const next = clampZoom(nextScale);
  return { scale: next, x: point.x - (point.x - x) * (next / scale), y: point.y - (point.y - y) * (next / scale) };
}

export function fitZoom(bounds, viewport, margin = 20) {
  if (bounds.width <= 0 || bounds.height <= 0) return 1;
  return Math.min(1, (viewport.width - margin * 2) / bounds.width, (viewport.height - margin * 2) / bounds.height);
}

export function durationShare(duration, traceDuration) {
  if (!traceDuration) return null;
  return Math.min(100, Math.max(0, duration / traceDuration * 100));
}

if (typeof document !== 'undefined') {
  const data = JSON.parse(document.getElementById('graph-data').textContent);
  const root = document.getElementById('graph-root');
  if (!root) throw new Error('Missing graph root');
  root.textContent = '';
  const nodes = buildTree(data);
  nodes[0].state = data.trace.state;
  nodes[0].status = data.trace.status;
  nodes[0].duration = data.trace.duration_ms;
  nodes[0].app = data.trace.app;
  nodes[0].error = data.trace.error; nodes[0].input = data.trace.input; nodes[0].output = data.trace.output; nodes[0].attributes = data.trace.attributes;
  const origins = failureOrigins(nodes);
  let expansion = initialExpansion(nodes);
  let expanded = expansion.expanded;
  let visible = expansion.visible;
  let selected = origins[0] ?? (data.trace.state === 'failed' ? 0 : null);
  let scale = 1;
  let tx = 0;
  let ty = 0;
  const page = document.querySelector('.graph-page');
  const canvas = document.createElement('section'); canvas.className = 'graph-canvas'; canvas.setAttribute('role', 'tree'); canvas.setAttribute('aria-label', 'Trace graph'); canvas.tabIndex = 0;
  const layer = document.createElement('div'); layer.className = 'graph-layer'; canvas.append(layer);
  const overlay = document.createElement('div'); overlay.className = 'graph-overlay';
  const title = document.createElement('h1'); title.className = 'graph-title'; title.textContent = `${data.trace.name} · ${data.trace.status}`; overlay.append(title);
  const failureBar = document.createElement('div'); failureBar.className = 'graph-failures';
  const failurePill = document.createElement('span'); failurePill.className = 'graph-failure-pill';
  const nextButton = document.createElement('button'); nextButton.type = 'button'; nextButton.textContent = 'Next failure'; failureBar.append(failurePill, nextButton); overlay.append(failureBar);
  const zoom = document.createElement('div'); zoom.className = 'graph-zoom';
  const minus = document.createElement('button'); minus.type = 'button'; minus.textContent = '−'; minus.setAttribute('aria-label','Zoom out');
  const percent = document.createElement('button'); percent.type='button'; percent.textContent='100%'; percent.title='Reset to 100%. Ctrl + wheel zooms.';
  const plus = document.createElement('button'); plus.type='button'; plus.textContent='+'; plus.setAttribute('aria-label','Zoom in');
  const fitButton = document.createElement('button'); fitButton.type='button'; fitButton.textContent='Fit';
  zoom.append(minus,percent,plus,fitButton); overlay.append(zoom);
  const notice = document.createElement('div'); notice.className='graph-live'; notice.setAttribute('aria-live','polite'); overlay.append(notice);
  const panel = document.createElement('aside'); panel.className='graph-detail'; panel.setAttribute('aria-label','Span details');
  root.append(canvas, panel); canvas.append(overlay);
  const svg = document.createElementNS('http://www.w3.org/2000/svg','svg'); svg.classList.add('graph-connectors'); layer.append(svg);
  const cards = new Map();
  const animation = matchMedia('(prefers-reduced-motion: reduce)').matches ? 'none' : 'transform 150ms ease';
  function allPositions() { return layout(nodes); }
  function updateTransform() { layer.style.transform = `translate(${tx}px, ${ty}px) scale(${scale})`; percent.textContent = `${Math.round(scale*100)}%`; }
  function boundsFor(indices, positions=allPositions()) {
    const points=indices.map(i=>positions[i]).filter(Boolean); if (!points.length) return {x:0,y:0,width:220,height:56};
    const minX=Math.min(...points.map(p=>p.x)), maxX=Math.max(...points.map(p=>p.x)), minY=Math.min(...points.map(p=>p.y)), maxY=Math.max(...points.map(p=>p.y));
    return {x:minX,y:minY,width:maxX-minX+220,height:maxY-minY+56};
  }
  function fitGraph() { const b=boundsFor(visible), v={width:canvas.clientWidth,height:canvas.clientHeight}; scale=fitZoom(b,v,64); tx=(v.width-b.width*scale)/2-b.x*scale; ty=(v.height-b.height*scale)/2-b.y*scale; updateTransform(); }
  function panTo(index) { const p=allPositions()[index]; if(!p)return; const w=220*scale,h=56*scale, pad=12; const left=tx+p.x*scale,top=ty+p.y*scale; if(left<pad)tx+=pad-left; else if(left+w>canvas.clientWidth-pad)tx-=left+w-(canvas.clientWidth-pad); if(top<pad)ty+=pad-top; else if(top+h>canvas.clientHeight-pad)ty-=top+h-(canvas.clientHeight-pad); updateTransform(); }
  function showPanel(index) {
    panel.textContent=''; if(index==null){panel.classList.remove('open');return;}
    const node=nodes[index]; panel.classList.add('open');
    const heading=document.createElement('h2');heading.textContent=node.name;panel.append(heading);
    const meta=document.createElement('p');meta.textContent=`${node.status ?? node.state ?? 'unknown'} · ${node.duration_ms ?? 0} ms${node.id == null?'':` · ${node.id}`}`;panel.append(meta);
    const payload=node;
    const sections=[['Error',payload.error],['Input',payload.input],['Output',payload.output],['Attributes',payload.attributes]];
    let any=false; for(const [label,value] of sections){if(value==null)continue;any=true;const h=document.createElement('h3');h.textContent=label;panel.append(h);const pre=document.createElement('pre');pre.tabIndex=0;pre.textContent=JSON.stringify(value,null,2);panel.append(pre);}
    if(!any){const p=document.createElement('p');p.textContent='No payload was recorded';panel.append(p);}
    requestAnimationFrame(()=>panTo(index));
  }
  function render() {
    const positions=allPositions(); visible = new Set([0]); const stack=[0]; while(stack.length){const p=stack.pop();if(!expanded.has(p))continue; for(const child of nodes[p].children){visible.add(child);stack.push(child);}}
    for(const [i,el] of cards) if(!visible.has(i)){el.remove();cards.delete(i);}
    for(let i=0;i<nodes.length;i++) if(visible.has(i)&&!cards.has(i)){
      const n=nodes[i], el=document.createElement('div');el.className=`graph-card state-${n.state ?? 'unknown'}`;el.setAttribute('role','treeitem');el.tabIndex=-1;el.dataset.index=String(i);
      const marker=document.createElement('span');marker.className='graph-marker';marker.setAttribute('aria-hidden','true');marker.textContent=({ok:'✓',failed:'!',running:'◷',unknown:'·'})[n.state]??'·';el.append(marker);
      const body=document.createElement('span');body.className='graph-card-copy';const name=document.createElement('span');name.className='graph-name';name.textContent=n.name;const subtitle=document.createElement('span');subtitle.className='graph-subtitle';subtitle.textContent=`${n.status ?? n.state ?? 'unknown'} · ${n.duration_ms ?? 0} ms`;body.append(name,subtitle);el.append(body);
      if(n.children.length){const badge=document.createElement('span');badge.className='graph-badge';badge.setAttribute('aria-hidden','true');el.append(badge);}
      if(i>0&&n.kind!=='unattached'){const share=durationShare(n.duration_ms,data.trace.duration_ms);if(share!=null){const bar=document.createElement('span');bar.className='graph-duration';bar.setAttribute('aria-hidden','true');bar.style.transform=`scaleX(${share/100})`;el.append(bar);}}
      el.addEventListener('click',()=>select(i,true));el.addEventListener('focus',()=>select(i,false));el.addEventListener('dblclick',()=>toggle(i));cards.set(i,el);layer.append(el);
    }
    const svgNS='http://www.w3.org/2000/svg';while(svg.firstChild)svg.firstChild.remove();const edgePaths=failurePaths(nodes).flat();const failures=new Set(edgePaths);
    for(const i of visible){const n=nodes[i];for(const child of n.children){if(!visible.has(child))continue;const a=positions[i],b=positions[child],path=document.createElementNS(svgNS,'path');path.setAttribute('d',`M ${a.x+220} ${a.y+28} C ${a.x+250} ${a.y+28}, ${b.x-30} ${b.y+28}, ${b.x} ${b.y+28}`);path.setAttribute('class',failures.has(child)?'failure-edge':'');svg.append(path);}}
    for(const i of visible){const el=cards.get(i),n=nodes[i],p=positions[i];el.style.transform=`translate(${p.x}px,${p.y}px)`;el.style.transition=animation;el.setAttribute('aria-level',String(depth(i)+1));const siblings=n.parent==null?[i]:nodes[n.parent].children;el.setAttribute('aria-posinset',String(siblings.indexOf(i)+1));el.setAttribute('aria-setsize',String(siblings.length));el.setAttribute('aria-label',`${n.name}, ${n.status ?? n.state ?? 'unknown'}, ${n.duration_ms ?? 0} ms`);el.setAttribute('aria-selected',String(selected===i));el.tabIndex=selected===i?0:-1;if(n.children.length)el.setAttribute('aria-expanded',String(expanded.has(i)));else el.removeAttribute('aria-expanded');const badge=el.querySelector('.graph-badge');if(badge){const hidden=countHidden(i);badge.textContent=expanded.has(i)?String(n.children.length):`+${hidden}`;}}
    updateTransform();failurePill.textContent=origins.length?`Failure ${Math.max(1,origins.indexOf(selected)+1)} of ${origins.length}`:'';nextButton.disabled=!origins.length;
  }
  function depth(i){let d=0;for(let p=nodes[i].parent;p!=null;p=nodes[p].parent)d++;return d;}
  function countHidden(i){let total=0,stack=[...nodes[i].children];while(stack.length){const x=stack.pop();total++;stack.push(...nodes[x].children);}return total;}
  function select(i,explicit){selected=i;render();showPanel(i);if(explicit)panTo(i);}
  function toggle(i){if(!nodes[i].children.length)return;if(expanded.has(i)){if(selected!==i){for(let p=nodes[selected]?.parent;p!=null;p=nodes[p].parent)if(p===i){selected=i;notice.textContent='Selection moved to collapsed card';break;}}expanded.delete(i);}else {const count=countHidden(i);if(visible.size+count>CARD_LIMIT){notice.textContent='Expansion limit reached. Use the list view.';return;}expanded.add(i);}render();if(selected===i)showPanel(i);}
  nextButton.addEventListener('click',()=>{const result=nextFailure(nodes,origins,selected,expanded);if(result.refused){notice.textContent='Expansion limit reached. Use the list view.';return;}expanded=result.expanded;select(result.index,true);notice.textContent='Next failure';});
  minus.addEventListener('click',()=>setZoom(scale/1.2));plus.addEventListener('click',()=>setZoom(scale*1.2));percent.addEventListener('click',()=>setZoom(1));fitButton.addEventListener('click',fitGraph);
  function setZoom(s,point){const next=clampZoom(s);if(point){const t=zoomAroundPoint({scale,x:tx,y:ty},point,next);scale=t.scale;tx=t.x;ty=t.y;}else scale=next;updateTransform();}
  canvas.addEventListener('keydown',e=>{if(['+','=','-','0','1'].includes(e.key)){e.preventDefault();if(e.key==='1')fitGraph();else setZoom(e.key==='0'?1:scale*(e.key==='-'?1/1.2:1.2));return;}const i=Number(document.activeElement?.dataset.index);const target=keyboardTarget(e.key,nodes,i,expanded,allPositions());if(target.action==='toggle'){e.preventDefault();toggle(i);}else if(target.action==='close'){e.preventDefault();panel.classList.remove('open');selected=null;render();cards.get(i)?.focus({preventScroll:true});}else if(target.action==='nextFailure'){e.preventDefault();nextButton.click();}else if(target.index!=null){e.preventDefault();if(target.action==='expand')expanded.add(i);render();const el=cards.get(target.index);el?.focus({preventScroll:true});select(target.index,false);panTo(target.index);}});
  canvas.addEventListener('wheel',e=>{e.preventDefault();const factor=e.deltaMode===1?16:e.deltaMode===2?canvas.clientHeight:1;const dx=e.deltaX*factor,dy=e.deltaY*factor;if(e.ctrlKey||e.metaKey){const r=canvas.getBoundingClientRect();setZoom(scale*Math.exp(-dy*.002),{x:e.clientX-r.left,y:e.clientY-r.top});}else{tx-=dx;ty-=dy;updateTransform();}},{passive:false});
  let drag=null;canvas.addEventListener('pointerdown',e=>{if(e.target.closest('.graph-card,.graph-overlay,.graph-detail'))return;drag={x:e.clientX-tx,y:e.clientY-ty,id:e.pointerId};canvas.setPointerCapture(e.pointerId);});canvas.addEventListener('pointermove',e=>{if(drag){tx=e.clientX-drag.x;ty=e.clientY-drag.y;updateTransform();}});canvas.addEventListener('pointerup',()=>drag=null);canvas.addEventListener('click',e=>{if(e.target===canvas){selected=null;panel.classList.remove('open');render();}});
  function resize(){if(selected!=null)panTo(selected);}window.addEventListener('resize',resize);if(typeof ResizeObserver!=='undefined')new ResizeObserver(resize).observe(panel);
  render(); if(origins.length||data.trace.state==='failed'){if(innerWidth>=900)showPanel(selected);}else fitGraph();
}
