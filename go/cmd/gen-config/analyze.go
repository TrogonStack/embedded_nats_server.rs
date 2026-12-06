package main

import (
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
)

// kind is the shape of a config value.
type kind int

const (
	kBool kind = iota
	kInt
	kString
	kDuration
	kSize
	kStrList
	kValue
	kBlock
	kFloat
)

func (k kind) String() string {
	return [...]string{"bool", "int", "string", "duration", "size", "string-list", "value", "block", "float"}[k]
}

// container says how a block is embedded in its parent key.
type container int

const (
	cSingle container = iota
	cList
	cMap
)

func (c container) String() string {
	return [...]string{"block", "block-list", "block-map"}[c]
}

type field struct {
	keys   []string // keys[0] is the canonical key, the rest are aliases
	kind   kind
	cont   container
	block  *block
	source string // auto, override

	shadow     []string
	shadowKeys []string
}

func (f *field) key() string { return f.keys[0] }

type block struct {
	label     string // function name, or function.key for inline blocks
	name      string // Rust type name
	fields    []*field
	synthetic bool
}

type row struct {
	path    string
	aliases []string
	kind    string
	source  string
}

type analysis struct {
	fset    *token.FileSet
	funcs   map[string]*ast.FuncDecl
	blocks  map[string]*block
	visited map[string]bool // functions that hold key switches and were reached
	errs    []string
	rows    []row
	root    *block

	usedPreferred map[string]bool
}

func (a *analysis) errf(format string, args ...any) {
	a.errs = append(a.errs, fmt.Sprintf(format, args...))
}

func parseServerDir(dir string) (*analysis, error) {
	fset := token.NewFileSet()
	entries, err := os.ReadDir(dir)
	if err != nil {
		return nil, err
	}
	a := &analysis{
		fset:    fset,
		funcs:   map[string]*ast.FuncDecl{},
		blocks:  map[string]*block{},
		visited: map[string]bool{},
	}
	for _, e := range entries {
		n := e.Name()
		if e.IsDir() || !strings.HasSuffix(n, ".go") || strings.HasSuffix(n, "_test.go") {
			continue
		}
		f, err := parser.ParseFile(fset, filepath.Join(dir, n), nil, 0)
		if err != nil {
			return nil, err
		}
		for _, d := range f.Decls {
			if fd, ok := d.(*ast.FuncDecl); ok && fd.Recv == nil {
				a.funcs[fd.Name.Name] = fd
			}
		}
		for _, d := range f.Decls {
			// Methods are keyed "Recv.Name" so processConfigFileLine can be found.
			if fd, ok := d.(*ast.FuncDecl); ok && fd.Recv != nil && fd.Name.Name == rootFuncName {
				a.funcs[fd.Name.Name] = fd
			}
		}
	}
	return a, nil
}

// keySwitch is a switch statement over a config key.
type keySwitch struct {
	sw *ast.SwitchStmt
}

func tagIdent(e ast.Expr) string {
	switch t := e.(type) {
	case *ast.Ident:
		return t.Name
	case *ast.CallExpr:
		if se, ok := t.Fun.(*ast.SelectorExpr); ok {
			if p, ok := se.X.(*ast.Ident); ok && p.Name == "strings" && se.Sel.Name == "ToLower" && len(t.Args) == 1 {
				if id, ok := t.Args[0].(*ast.Ident); ok {
					return id.Name
				}
			}
		}
	}
	return ""
}

// keySwitches returns every switch in fd whose tag is a config key: a range
// key variable, or the string parameter k.
func keySwitches(fd *ast.FuncDecl) []*ast.SwitchStmt {
	keys := map[string]bool{}
	if fd.Type.Params != nil {
		for _, p := range fd.Type.Params.List {
			for _, n := range p.Names {
				if n.Name == "k" {
					keys["k"] = true
				}
			}
		}
	}
	ast.Inspect(fd, func(n ast.Node) bool {
		if r, ok := n.(*ast.RangeStmt); ok {
			if id, ok := r.Key.(*ast.Ident); ok && id.Name != "_" {
				keys[id.Name] = true
			}
		}
		return true
	})
	var out []*ast.SwitchStmt
	ast.Inspect(fd, func(n ast.Node) bool {
		sw, ok := n.(*ast.SwitchStmt)
		if !ok || sw.Tag == nil {
			return true
		}
		id := tagIdent(sw.Tag)
		if id == "" || !keys[id] {
			return true
		}
		for _, c := range sw.Body.List {
			for _, e := range c.(*ast.CaseClause).List {
				if bl, ok := e.(*ast.BasicLit); ok && bl.Kind == token.STRING {
					out = append(out, sw)
					return true
				}
			}
		}
		return true
	})
	return out
}

// probes returns string-literal map lookups such as m["dir"].
func probes(fd *ast.FuncDecl) []string {
	seen := map[string]bool{}
	var out []string
	ast.Inspect(fd, func(n ast.Node) bool {
		ix, ok := n.(*ast.IndexExpr)
		if !ok {
			return true
		}
		if bl, ok := ix.Index.(*ast.BasicLit); ok && bl.Kind == token.STRING {
			s, _ := strconv.Unquote(bl.Value)
			if !seen[s] {
				seen[s] = true
				out = append(out, s)
			}
		}
		return true
	})
	sort.Strings(out)
	return out
}

type clauseInfo struct {
	keys  []string
	types map[string]bool
	calls map[string]bool
}

func clauseKeys(cc *ast.CaseClause) (keys []string, ok bool) {
	if len(cc.List) == 0 {
		return nil, false // default
	}
	for _, e := range cc.List {
		bl, isLit := e.(*ast.BasicLit)
		if !isLit || bl.Kind != token.STRING {
			return nil, false
		}
		s, _ := strconv.Unquote(bl.Value)
		keys = append(keys, s)
	}
	return keys, true
}

func typeString(e ast.Expr) string {
	switch t := e.(type) {
	case *ast.Ident:
		return t.Name
	case *ast.ArrayType:
		return "[]" + typeString(t.Elt)
	case *ast.MapType:
		return "map[" + typeString(t.Key) + "]" + typeString(t.Value)
	case *ast.InterfaceType:
		return "any"
	case *ast.SelectorExpr:
		return typeString(t.X) + "." + t.Sel.Name
	case *ast.StarExpr:
		return "*" + typeString(t.X)
	}
	return "?"
}

func inspectClause(cc *ast.CaseClause) clauseInfo {
	ci := clauseInfo{types: map[string]bool{}, calls: map[string]bool{}}
	for _, s := range cc.Body {
		ast.Inspect(s, func(n ast.Node) bool {
			switch x := n.(type) {
			case *ast.TypeAssertExpr:
				if x.Type != nil {
					ci.types[typeString(x.Type)] = true
				}
			case *ast.CaseClause:
				// Cases of a type switch such as `case bool:`.
				_ = x
			case *ast.CallExpr:
				switch f := x.Fun.(type) {
				case *ast.Ident:
					ci.calls[f.Name] = true
				case *ast.SelectorExpr:
					if p, ok := f.X.(*ast.Ident); ok && p.Name == "time" {
						ci.calls["time."+f.Sel.Name] = true
					}
				}
			case *ast.TypeSwitchStmt:
				// `switch vv := v.(type) { case bool: ... }`
				for _, c := range x.Body.List {
					for _, e := range c.(*ast.CaseClause).List {
						ci.types[typeString(e)] = true
					}
				}
			}
			return true
		})
	}
	return ci
}

func sortedKeys(m map[string]bool) []string {
	out := make([]string, 0, len(m))
	for k := range m {
		out = append(out, k)
	}
	sort.Strings(out)
	return out
}

func (ci clauseInfo) describe() string {
	return fmt.Sprintf("types=%v calls=%v", sortedKeys(ci.types), sortedKeys(ci.calls))
}
