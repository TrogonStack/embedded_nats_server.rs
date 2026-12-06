package main

// rootFuncName is the config parser entry point (a method on *Options).
const rootFuncName = "processConfigFileLine"

// rootRustName is the Rust type generated for the top level config.
const rootRustName = "Config"

// rustNames maps each parser function that holds config keys to the Rust type
// generated for it. A function that is reached but missing here fails the run.
var rustNames = map[string]string{
	rootFuncName:                 rootRustName,
	"parseCluster":               "Cluster",
	"parseCompression":           "Compression",
	"parseGateway":               "Gateway",
	"parseJetStreamForAccount":   "AccountJetStream",
	"parseJetStreamLimits":       "JetStreamLimits",
	"parseJetStreamLimitsBatch":  "JetStreamBatchLimits",
	"parseJetStreamTPM":          "JetStreamTpm",
	"parseJetStream":             "JetStreamConfig",
	"parseLeafNodes":             "LeafNodes",
	"parseLeafAuthorization":     "LeafAuthorization",
	"parseLeafUsers":             "LeafUser",
	"parseRemoteLeafNodes":       "LeafRemote",
	"parseGateways":              "GatewayRemote",
	"parseAccountLimits":         "AccountLimits",
	"parseAccountMsgTrace":       "AccountMsgTrace",
	"parseAccounts":              "Account",
	"parseAccount":               "AccountSubject",
	"parseExportStreamOrService": "Export",
	"parseImportStreamOrService": "Import",
	"parseAuthorization":         "Authorization",
	"parseUsers":                 "User",
	"parseAuthCallout":           "AuthCallout",
	"parseUserPermissions":       "Permissions",
	"parseSubjectPermission":     "SubjectPermission",
	"parseAllowResponses":        "AllowResponses",
	"parseTLS":                   "Tls",
	"parseSimpleAuth":            "SimpleAuthorization",
	"parseWebsocket":             "Websocket",
	"parseMQTT":                  "Mqtt",
	"parseProxies":               "Proxies",
	"parseProxiesTrusted":        "TrustedProxy",
	"parseOCSPPeer":              "OcspPeer",
	"parseOCSPResponseCache":     "OcspCache",
}

// delegates maps helper functions that only forward to another key parser.
var delegates = map[string]string{
	"getTLSConfig":             "parseTLS",
	"parseAccountExports":      "parseExportStreamOrService",
	"parseAccountImports":      "parseImportStreamOrService",
	"parseVariablePermissions": "parseSubjectPermission",
	"parseOldPermissionStyle":  "parseSubjectPermission",
}

// containers says how a parser's block sits under its parent key. Functions
// not listed hold a single block.
var containers = map[string]container{
	"parseAccounts":              cMap,
	"parseUsers":                 cList,
	"parseLeafUsers":             cList,
	"parseRemoteLeafNodes":       cList,
	"parseGateways":              cList,
	"parseExportStreamOrService": cList,
	"parseImportStreamOrService": cList,
	"parseProxiesTrusted":        cList,
}

// scalarCalls maps value parsing helpers to the kind they produce.
var scalarCalls = map[string]kind{
	"parseListen":        kString, // port or host:port
	"parseDuration":      kDuration,
	"time.ParseDuration": kDuration,
	"getStorageSize":     kSize,
	"parseStringArray":   kStrList,
	"parsePermSubjects":  kStrList,
	"parseURLs":          kStrList,
}

// synthField is a field of a hand-described block.
type synthField struct {
	key  string
	kind kind
}

// override classifies a key the generator cannot infer from the AST.
type override struct {
	kind   kind
	reason string
	// For kBlock: a hand-described block with these fields.
	name   string
	fields []synthField
	cont   container
	// Functions whose keys are only documented in the manifest, because the
	// override covers their keys with a raw value.
	shadow     []string
	shadowKeys []string
}

// overrides is keyed by "function.key" using the canonical (first) key, or
// "function.key.subkey" for blocks nested inside a clause.
var overrides = map[string]override{
	// Values that take several shapes, or free form maps.
	"processConfigFileLine.resolver": {kind: kValue, reason: "string (MEM or URL) or a map",
		shadowKeys: []string{"dir", "type", "allow_delete", "hard_delete", "limit", "ttl", "interval", "timeout"}},
	"processConfigFileLine.resolver_preload":  {kind: kValue, reason: "map of account to JWT"},
	"processConfigFileLine.server_metadata":   {kind: kValue, reason: "map of strings"},
	"processConfigFileLine.feature_flags":     {kind: kValue, reason: "map of booleans"},
	"processConfigFileLine.default_js_domain": {kind: kValue, reason: "map of account to domain"},
	"processConfigFileLine.mappings":          {kind: kValue, reason: "map of subject to destinations", shadow: []string{"parseAccountMapDest"}},
	"parseAccounts.mappings":                  {kind: kValue, reason: "map of subject to destinations", shadow: []string{"parseAccountMapDest"}},
	"parseWebsocket.headers":                  {kind: kValue, reason: "map of strings"},
	"parseTLS.verify":                         {kind: kValue, reason: "boolean or the string optional"},
	"parseTLS.handshake_first":                {kind: kValue, reason: "boolean, auto, or a duration string"},

	// Scalars whose type is only visible inside a helper.
	"processConfigFileLine.system_account": {kind: kString, reason: "validated elsewhere"},
	"parseJetStream.cipher":                {kind: kString, reason: "checked by setJetStreamEkCipher"},
	"parseJetStreamTPM.cipher":             {kind: kString, reason: "checked by setJetStreamEkCipher"},
	"parseTLS.min_version":                 {kind: kString, reason: "checked by parseTLSVersion"},
	"parseTLS.certs.cert_file":             {kind: kString, reason: "nested key without a type assertion"},
	"parseTLS.certs.key_file":              {kind: kString, reason: "nested key without a type assertion"},
	"parseUsers.allowed_connection_types":  {kind: kStrList, reason: "checked by parseAllowedConnectionTypes"},
	"parseCompression.rtt_thresholds":      {kind: kStrList, reason: "list of duration strings"},
	"parseMQTT.consumer_replicas":          {kind: kInt, reason: "accepted and ignored with a warning"},
	"parseAccountMsgTrace.dest":            {kind: kString, reason: "checked by a closure"},
	"parseAccountMsgTrace.sampling":        {kind: kValue, reason: "integer or percentage string"},

	// Blocks that are described by hand.
	"parseExportStreamOrService.latency": {kind: kBlock, name: "ServiceLatency", reason: "keys are read with map lookups",
		fields: []synthField{{"subject", kString}, {"sampling", kValue}}},
	"parseRemoteLeafNodes.jetstream_cluster_migrate": {kind: kBlock, name: "LeafMigrate", reason: "bool or a map read with a map lookup",
		fields: []synthField{{"leader_migrate_delay", kDuration}}},
}

// ignoredProbes are string-literal map lookups that are covered by an
// override of the clause that contains them.
var ignoredProbes = map[string]string{
	"processConfigFileLine.dir":                 "resolver override",
	"processConfigFileLine.type":                "resolver override",
	"processConfigFileLine.allow_delete":        "resolver override",
	"processConfigFileLine.hard_delete":         "resolver override",
	"processConfigFileLine.limit":               "resolver override",
	"processConfigFileLine.ttl":                 "resolver override",
	"processConfigFileLine.interval":            "resolver override",
	"processConfigFileLine.timeout":             "resolver override",
	"parseRemoteLeafNodes.leader_migrate_delay": "jetstream_cluster_migrate override",
}

// coveredFuncs are functions with key switches that the walk never reaches
// because an override stands in for them. Functions listed in an override's
// shadow field are covered automatically.
var coveredFuncs = map[string]string{}

// preferred maps "function.firstkey" (the parser's own first case key) to the
// spelling used by the nats-server documentation, which becomes the canonical
// key in the generated Rust. The parser's first key is kept as an alias. An
// entry whose key the parser no longer accepts, or that no longer matches a
// parser key at all, fails generation. When the docs do not settle it, the
// parser's first key is kept.
var preferred = map[string]string{
	"processConfigFileLine.leaf": "leafnodes",

	"parseUserPermissions.pub":                     "publish",
	"parseUserPermissions.sub":                     "subscribe",
	"parseUserPermissions.publish_allow_responses": "allow_responses",

	"parseAuthorization.default_permission": "default_permissions",
	"parseAuthorization.pass":               "password",
	"parseLeafAuthorization.pass":           "password",
	"parseLeafUsers.pass":                   "password",
	"parseSimpleAuth.pass":                  "password",
	"parseUsers.pass":                       "password",
	"parseUsers.permission":                 "permissions",

	"parseRemoteLeafNodes.creds":        "credentials",
	"parseLeafNodes.leafnode_advertise": "advertise",

	"parseJetStream.store": "store_dir",
	"parseJetStream.sync":  "sync_interval",

	"parseJetStreamForAccount.max_memory": "max_mem",
	"parseJetStreamForAccount.max_store":  "max_file",

	"parseGateway.reject_unknown":          "reject_unknown_cluster",
	"parseExportStreamOrService.response":  "response_type",
	"parseExportStreamOrService.threshold": "response_threshold",
}
