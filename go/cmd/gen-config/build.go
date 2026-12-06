package main

import (
	"fmt"
	"go/ast"
	"sort"
	"strings"
	"unicode"
)

func (a *analysis) resolve(name string) string {
	if to, ok := delegates[name]; ok {
		return to
	}
	return name
}

// isBlockFunc reports whether name is a parser function that holds config keys.
func (a *analysis) isBlockFunc(name string) bool {
	name = a.resolve(name)
	fd, ok := a.funcs[name]
	if !ok {
		return false
	}
	return len(keySwitches(fd)) > 0
}

func pascal(key string) string {
	var b strings.Builder
	up := true
	for _, r := range key {
		if r == '_' || r == '-' {
			up = true
			continue
		}
		if up {
			b.WriteRune(unicode.ToUpper(r))
			up = false
		} else {
			b.WriteRune(r)
		}
	}
	return b.String()
}

// buildFunc builds the block for a parser function.
func (a *analysis) buildFunc(name string) *block {
	name = a.resolve(name)
	if b, ok := a.blocks[name]; ok {
		return b
	}
	fd := a.funcs[name]
	rn, ok := rustNames[name]
	if !ok {
		a.errf("function %s has config keys but no entry in rustNames", name)
		rn = "Unnamed" + name
	}
	b := &block{label: name, name: rn}
	a.blocks[name] = b
	a.visited[name] = true
	a.fillBlock(b, fd, name, rn)
	// Probes in a visited function must be accounted for.
	for _, p := range probes(fd) {
		if _, ok := ignoredProbes[name+"."+p]; ok {
			continue
		}
		a.errf("unclassified lookup %s[%q]: add it to ignoredProbes or classify it", name, p)
	}
	return b
}

// fillBlock adds one field per case clause of the top level key switches of fd.
func (a *analysis) fillBlock(b *block, fd *ast.FuncDecl, label, rustPrefix string) {
	all := keySwitches(fd)
	// Parent clause of each switch: innermost clause of another key switch
	// that contains it.
	parent := func(sw *ast.SwitchStmt) *ast.CaseClause {
		var best *ast.CaseClause
		for _, o := range all {
			if o == sw {
				continue
			}
			for _, c := range o.Body.List {
				cc := c.(*ast.CaseClause)
				if cc.Pos() <= sw.Pos() && sw.End() <= cc.End() {
					if best == nil || (cc.Pos() >= best.Pos() && cc.End() <= best.End()) {
						best = cc
					}
				}
			}
		}
		return best
	}
	a.fillSwitches(b, fd, label, rustPrefix, all, nil, parent)
}

func (a *analysis) fillSwitches(b *block, fd *ast.FuncDecl, label, rustPrefix string,
	all []*ast.SwitchStmt, within *ast.CaseClause, parent func(*ast.SwitchStmt) *ast.CaseClause) {

	for _, sw := range all {
		if parent(sw) != within {
			continue
		}
		for _, c := range sw.Body.List {
			cc := c.(*ast.CaseClause)
			keys, ok := clauseKeys(cc)
			if !ok {
				if len(cc.List) > 0 {
					a.errf("%s: key switch has a non literal case", label)
				}
				continue
			}
			f := a.classify(fd, label, rustPrefix, cc, keys, all, parent)
			b.fields = append(b.fields, f)
		}
	}
}

func (a *analysis) classify(fd *ast.FuncDecl, label, rustPrefix string, cc *ast.CaseClause, keys []string,
	all []*ast.SwitchStmt, parent func(*ast.SwitchStmt) *ast.CaseClause) *field {

	canon := keys[0]
	path := label + "." + canon
	ci := inspectClause(cc)
	f := &field{keys: a.applyPreferred(path, keys), source: "auto"}

	if ov, ok := overrides[path]; ok {
		f.source = "override"
		f.kind = ov.kind
		if ov.kind == kBlock {
			f.cont = ov.cont
			if ov.name == "" || len(ov.fields) == 0 {
				a.errf("override %s: block overrides need a name and fields", path)
			}
			sb := &block{label: path, name: ov.name, synthetic: true}
			for _, sf := range ov.fields {
				sb.fields = append(sb.fields, &field{keys: []string{sf.key}, kind: sf.kind, source: "override"})
			}
			f.block = sb
		}
		for _, s := range ov.shadow {
			a.visited[s] = true
		}
		f.shadow, f.shadowKeys = ov.shadow, ov.shadowKeys
		return f
	}

	// Nested key switch: an inline block.
	var nested []*ast.SwitchStmt
	for _, sw := range all {
		if parent(sw) == cc {
			nested = append(nested, sw)
		}
	}
	if len(nested) > 0 {
		nb := &block{label: path, name: nestedName(rustPrefix, canon)}
		a.fillSwitches(nb, fd, path, nb.name, all, cc, parent)
		f.kind = kBlock
		f.block = nb
		if ci.types["[]any"] {
			f.cont = cList
		}
		return f
	}

	// Calls into other key parsers: a nested block.
	var blockCalls []string
	for c := range ci.calls {
		if a.isBlockFunc(c) {
			blockCalls = append(blockCalls, a.resolve(c))
		}
	}
	sort.Strings(blockCalls)
	blockCalls = dedupe(blockCalls)
	if len(blockCalls) == 1 {
		f.kind = kBlock
		f.block = a.buildFunc(blockCalls[0])
		f.cont = containers[blockCalls[0]]
		return f
	}
	if len(blockCalls) > 1 {
		a.errf("%s: calls several key parsers %v", path, blockCalls)
		f.kind = kValue
		return f
	}

	// Scalars.
	var specific []kind
	seen := map[kind]bool{}
	for c := range ci.calls {
		if k, ok := scalarCalls[c]; ok && !seen[k] {
			seen[k] = true
			specific = append(specific, k)
		}
	}
	has := func(t string) bool { return ci.types[t] }
	switch {
	case len(specific) > 1:
	case len(specific) == 1:
		k := specific[0]
		switch k {
		case kDuration, kSize:
			if !has("bool") && !has("[]any") && !has("[]string") && !has("map[string]any") {
				f.kind = k
				return f
			}
		case kStrList:
			if !has("bool") && !has("int64") && !has("map[string]any") {
				f.kind = k
				return f
			}
		case kString:
			if !has("bool") && !has("map[string]any") && !has("[]any") {
				f.kind = k
				return f
			}
		}
	default:
		var found []kind
		n := 0
		if has("bool") {
			found = append(found, kBool)
			n++
		}
		switch {
		case has("float64"): // an integer is a valid float
			found = append(found, kFloat)
			n++
		case has("int64"):
			found = append(found, kInt)
			n++
		}
		list := has("[]any") || has("[]string")
		if list {
			found = append(found, kStrList)
			n++
		}
		if has("string") && !list {
			found = append(found, kString)
			n++
		}
		if has("map[string]any") {
			n += 2 // never inferred
		}
		for t := range ci.types {
			switch t {
			case "bool", "int64", "float64", "string", "[]any", "[]string", "map[string]any", "token", "any":
			default:
				n += 2 // a type the generator does not know
			}
		}
		if n == 1 {
			f.kind = found[0]
			return f
		}
	}
	a.errf("unclassified key %s (%s); add an override", path, ci.describe())
	f.kind = kValue
	return f
}

func nestedName(prefix, key string) string {
	if prefix == rootRustName {
		return pascal(key)
	}
	return prefix + pascal(key)
}

func dedupe(s []string) []string {
	var out []string
	for i, v := range s {
		if i == 0 || v != s[i-1] {
			out = append(out, v)
		}
	}
	return out
}

// emitRows records every key under path, once per place it appears.
func (a *analysis) emitRows(b *block, path string, depth int) {
	if depth > 24 {
		a.errf("config block nesting too deep at %s", path)
		return
	}
	for _, f := range b.fields {
		p := join(path, f.key())
		kind := f.kind.String()
		if f.kind == kBlock {
			kind = f.cont.String()
		}
		a.rows = append(a.rows, row{path: p, aliases: f.keys[1:], kind: kind, source: f.source})
		if f.kind == kBlock {
			sub := p
			if f.cont == cMap {
				sub = p + ".*"
			}
			a.emitRows(f.block, sub, depth+1)
		}
		a.shadowRows(f, p)
	}
}

func join(path, key string) string {
	if path == "" {
		return key
	}
	return path + "." + key
}

// run analyzes the server package and returns the root block.
func (a *analysis) run() {
	if _, ok := a.funcs[rootFuncName]; !ok {
		a.errf("root parser %s not found", rootFuncName)
		return
	}
	a.root = a.buildFunc(rootFuncName)
	// Every function with key switches must have been reached or be covered.
	var missed []string
	for name, fd := range a.funcs {
		if len(keySwitches(fd)) == 0 || a.visited[name] {
			continue
		}
		if _, ok := coveredFuncs[name]; ok {
			continue
		}
		missed = append(missed, name)
	}
	sort.Strings(missed)
	for _, m := range missed {
		a.errf("function %s holds config keys but is not reachable from %s; add it to coveredFuncs or fix the walk", m, rootFuncName)
	}
	for name := range coveredFuncs {
		if _, ok := a.funcs[name]; !ok {
			a.errf("coveredFuncs lists %s, which no longer exists", name)
		}
	}
	a.checkPreferredUsed()
	a.emitRows(a.root, "", 0)
	sort.SliceStable(a.rows, func(i, j int) bool { return a.rows[i].path < a.rows[j].path })
}

// applyPreferred makes the documented spelling the canonical key. The path is
// "function.firstkey" using the parser's own first key.
func (a *analysis) applyPreferred(path string, keys []string) []string {
	pref, ok := preferred[path]
	if !ok {
		return keys
	}
	if a.usedPreferred == nil {
		a.usedPreferred = map[string]bool{}
	}
	a.usedPreferred[path] = true
	out := []string{pref}
	found := false
	for _, k := range keys {
		if k == pref {
			found = true
			continue
		}
		out = append(out, k)
	}
	if !found {
		a.errf("preferred %s -> %s: the parser no longer accepts %q", path, pref, pref)
		return keys
	}
	return out
}

func (a *analysis) checkPreferredUsed() {
	for path := range preferred {
		if !a.usedPreferred[path] {
			a.errf("preferred table lists %s, which no longer exists", path)
		}
	}
}

func (a *analysis) failure() error {
	if len(a.errs) == 0 {
		return nil
	}
	sorted := append([]string(nil), a.errs...)
	sort.Strings(sorted)
	return fmt.Errorf("%d problem(s):\n  %s", len(sorted), strings.Join(sorted, "\n  "))
}

// shadowRows documents the keys behind a raw override in the manifest.
func (a *analysis) shadowRows(f *field, p string) {
	for _, k := range f.shadowKeys {
		a.rows = append(a.rows, row{path: join(p, k), kind: "raw", source: "override"})
	}
	for _, fn := range f.shadow {
		fd, ok := a.funcs[fn]
		if !ok {
			a.errf("shadow function %s not found", fn)
			continue
		}
		for _, sw := range keySwitches(fd) {
			for _, c := range sw.Body.List {
				keys, ok := clauseKeys(c.(*ast.CaseClause))
				if !ok {
					continue
				}
				a.rows = append(a.rows, row{path: join(p+".*", keys[0]), aliases: keys[1:], kind: "raw", source: "override"})
			}
		}
	}
}
