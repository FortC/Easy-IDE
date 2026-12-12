/**
 * 多语言本地智能联想词典与上下文推断引擎（按需动态加载，零首屏 JS 占用）。
 *
 * 覆盖：
 *  - Java / JS / TS / Vue / HTML / CSS / XML(pom.xml) / SQL / Python / Rust / C++ / Shell / YAML；
 *  - 关键字、常用标准库类型、注解（@）、成员点号联想（.）、IDEA/VSCode 常用代码模板（snippet）；
 *  - 当前编辑器缓冲区内的局部变量/参数/import/成员零延迟扫描与简单类型推断（无需等保存或 IPC）；
 *  - 前缀 + 驼峰首字母（如 SB → StringBuilder / AL → ArrayList）+ 子串三级打分。
 */
import { snippetCompletion, type Completion, type CompletionContext } from "@codemirror/autocomplete";
import type { Text } from "@codemirror/state";

export type LangGroup =
  | "java"
  | "js"
  | "ts"
  | "html"
  | "css"
  | "xml"
  | "sql"
  | "go"
  | "py"
  | "rust"
  | "cpp"
  | "shell"
  | "generic";

export interface RichItem {
  label: string;
  type: "keyword" | "class" | "interface" | "method" | "function" | "property" | "variable" | "constant" | "text" | "type";
  detail: string;
  apply?: string;
  isSnippet?: boolean;
  boost?: number;
}

export function detectLangGroup(path: string): LangGroup {
  const lower = path.replace(/\\/g, "/").toLowerCase();
  const ext = lower.split(".").pop() ?? "";
  if (ext === "java" || ext === "kt" || ext === "groovy") return "java";
  if (ext === "ts" || ext === "tsx" || ext === "mts" || ext === "cts") return "ts";
  if (ext === "js" || ext === "jsx" || ext === "mjs" || ext === "cjs") return "js";
  if (ext === "vue" || ext === "html" || ext === "htm" || ext === "svelte") return "html";
  if (ext === "css" || ext === "scss" || ext === "less") return "css";
  if (ext === "xml" || ext === "pom" || ext === "xsd" || ext === "wsdl") return "xml";
  if (ext === "sql") return "sql";
  if (ext === "go") return "go";
  if (ext === "py" || ext === "pyw") return "py";
  if (ext === "rs") return "rust";
  if (["c", "h", "cpp", "hpp", "cc", "cxx", "hh"].includes(ext)) return "cpp";
  if (["sh", "bash", "zsh"].includes(ext)) return "shell";
  return "generic";
}

function kwList(words: string[], detail = "关键字"): RichItem[] {
  return words.map((label) => ({ label, type: "keyword", detail }));
}

function typeList(words: string[], detail: string): RichItem[] {
  return words.map((label) => ({ label, type: "class", detail }));
}

function memberList(entries: [string, string, string?][]): RichItem[] {
  return entries.map(([label, detail, apply]) => ({
    label,
    type: label.includes("(") || (apply && apply.includes("(")) ? "method" : "property",
    detail,
    apply: apply ?? label,
    isSnippet: !!apply && apply.includes("${"),
  }));
}

// ==================== Java 语法 / JDK / 注解 / 模板 / 成员 ====================

const JAVA_KEYWORDS = kwList([
  "public", "private", "protected", "static", "final", "abstract", "synchronized", "volatile",
  "transient", "native", "strictfp", "default", "class", "interface", "enum", "record",
  "extends", "implements", "package", "import", "void", "return", "new", "this", "super",
  "if", "else", "for", "while", "do", "switch", "case", "break", "continue", "try", "catch",
  "finally", "throw", "throws", "instanceof", "boolean", "byte", "short", "int", "long",
  "float", "double", "char", "var", "true", "false", "null", "assert", "sealed", "permits",
]);

const JAVA_TYPES = [
  ...typeList([
    "String", "StringBuilder", "StringBuffer", "Object", "Class", "Integer", "Long", "Double",
    "Float", "Boolean", "Character", "Byte", "Short", "Number", "BigDecimal", "BigInteger",
    "Math", "System", "Runtime", "Thread", "Runnable", "Callable", "Future", "CompletableFuture",
    "List", "ArrayList", "LinkedList", "Map", "HashMap", "LinkedHashMap", "ConcurrentHashMap",
    "TreeMap", "Set", "HashSet", "LinkedHashSet", "TreeSet", "Queue", "Deque", "ArrayDeque",
    "Stack", "Collection", "Collections", "Arrays", "Objects", "Optional", "Stream", "Collectors",
    "Iterator", "Comparator", "Comparable", "Function", "BiFunction", "Consumer", "Supplier",
    "Predicate", "Date", "LocalDate", "LocalTime", "LocalDateTime", "Instant", "Duration",
    "ZoneId", "DateTimeFormatter", "SimpleDateFormat", "Calendar", "UUID", "Pattern", "Matcher",
    "File", "Path", "Paths", "Files", "InputStream", "OutputStream", "Reader", "Writer",
    "BufferedReader", "BufferedWriter", "InputStreamReader", "ByteArrayOutputStream",
    "StandardCharsets", "Charset", "IOException", "Exception", "RuntimeException",
    "IllegalArgumentException", "IllegalStateException", "NullPointerException",
    "UnsupportedOperationException", "Throwable", "AtomicInteger", "AtomicLong", "AtomicBoolean",
    "ExecutorService", "Executors", "TimeUnit",
  ], "JDK"),
  ...typeList([
    "StringUtils", "CollectionUtils", "BeanUtils", "ObjectUtils", "Logger", "LoggerFactory",
    "HttpServletRequest", "HttpServletResponse", "HttpSession", "ResponseEntity",
    "MultipartFile", "ModelAndView", "JSONObject", "JSONArray", "Record", "DataGridModel",
  ], "常用类"),
];

const JAVA_ANNOTATIONS: RichItem[] = [
  ["@Override", "重写父类/接口方法"],
  ["@Autowired", "Spring 自动注入"],
  ["@Resource", "按名称/类型注入"],
  ["@Service", "Spring 服务层组件"],
  ["@Component", "Spring 通用组件"],
  ["@Repository", "Spring 持久层组件"],
  ["@Controller", "Spring MVC 控制器"],
  ["@RestController", "Spring REST 控制器"],
  ["@RequestMapping", "路由映射", '@RequestMapping("${1}")'],
  ["@GetMapping", "GET 路由", '@GetMapping("${1}")'],
  ["@PostMapping", "POST 路由", '@PostMapping("${1}")'],
  ["@PutMapping", "PUT 路由", '@PutMapping("${1}")'],
  ["@DeleteMapping", "DELETE 路由", '@DeleteMapping("${1}")'],
  ["@RequestParam", "查询参数", '@RequestParam("${1}")'],
  ["@RequestBody", "请求体 JSON 反序列化"],
  ["@PathVariable", "路径变量", '@PathVariable("${1}")'],
  ["@Transactional", "声明式事务", "@Transactional(rollbackFor = Exception.class)"],
  ["@Value", "读取配置项", '@Value("${${1:key}}")'],
  ["@Configuration", "Spring 配置类"],
  ["@Bean", "声明 Bean"],
  ["@Data", "Lombok Getter/Setter/ToString"],
  ["@Getter", "Lombok Getter"],
  ["@Setter", "Lombok Setter"],
  ["@Builder", "Lombok 构造器模式"],
  ["@Slf4j", "Lombok 日志对象 log"],
  ["@Param", "MyBatis 参数名", '@Param("${1}")'],
  ["@Deprecated", "标记过时"],
  ["@SuppressWarnings", "抑制编译警告", '@SuppressWarnings("${1:unchecked}")'],
  ["@FunctionalInterface", "函数式接口"],
  ["@Test", "JUnit 单元测试"],
  ["@Nullable", "可为空"],
  ["@NotNull", "不可为空"],
].map(([label, detail, apply]) => ({
  label,
  type: "constant",
  detail,
  apply: apply ?? label,
  isSnippet: !!apply && apply.includes("${"),
}));

const JAVA_SNIPPETS: RichItem[] = [
  { label: "sout", type: "text", detail: "System.out.println()", apply: "System.out.println(${1});", isSnippet: true, boost: 20 },
  { label: "souf", type: "text", detail: "System.out.printf()", apply: 'System.out.printf("${1:%s}%n", ${2});', isSnippet: true, boost: 15 },
  { label: "psvm", type: "text", detail: "main 方法模板", apply: "public static void main(String[] args) {\n    ${1}\n}", isSnippet: true, boost: 20 },
  { label: "fori", type: "text", detail: "索引 for 循环", apply: "for (int ${1:i} = 0; ${1:i} < ${2:n}; ${1:i}++) {\n    ${3}\n}", isSnippet: true, boost: 18 },
  { label: "iter", type: "text", detail: "增强 for-each 循环", apply: "for (${1:var} ${2:item} : ${3:list}) {\n    ${4}\n}", isSnippet: true, boost: 18 },
  { label: "ifn", type: "text", detail: "判空 if (x == null)", apply: "if (${1:obj} == null) {\n    ${2}\n}", isSnippet: true, boost: 18 },
  { label: "inn", type: "text", detail: "判非空 if (x != null)", apply: "if (${1:obj} != null) {\n    ${2}\n}", isSnippet: true, boost: 18 },
  { label: "tryc", type: "text", detail: "try-catch 异常块", apply: "try {\n    ${1}\n} catch (${2:Exception} ${3:e}) {\n    ${4}\n}", isSnippet: true, boost: 16 },
  { label: "psf", type: "text", detail: "public static final", apply: "public static final ", isSnippet: false, boost: 14 },
  { label: "prsf", type: "text", detail: "private static final", apply: "private static final ", isSnippet: false, boost: 14 },
  { label: "psfs", type: "text", detail: "public static final String", apply: "public static final String ", isSnippet: false, boost: 14 },
  { label: "ret", type: "text", detail: "return 语句", apply: "return ${1};", isSnippet: true, boost: 12 },
];

const JAVA_MEMBERS: Record<string, RichItem[]> = {
  String: memberList([
    ["length()", "int · 字符长度"],
    ["isEmpty()", "boolean · 长度为 0"],
    ["isBlank()", "boolean · 空白串判断"],
    ["trim()", "String · 去除首尾空白"],
    ["equals()", "boolean · 内容相等", "equals(${1})"],
    ["equalsIgnoreCase()", "boolean · 忽略大小写相等", "equalsIgnoreCase(${1})"],
    ["contains()", "boolean · 包含子串", "contains(${1})"],
    ["startsWith()", "boolean · 前缀匹配", "startsWith(${1})"],
    ["endsWith()", "boolean · 后缀匹配", "endsWith(${1})"],
    ["substring()", "String · 截取子串", "substring(${1:0}, ${2})"],
    ["split()", "String[] · 按正则分割", 'split("${1:,}")'],
    ["replace()", "String · 替换字符/子串", "replace(${1}, ${2})"],
    ["replaceAll()", "String · 正则替换", "replaceAll(${1}, ${2})"],
    ["indexOf()", "int · 首次出现位置", "indexOf(${1})"],
    ["lastIndexOf()", "int · 最后出现位置", "lastIndexOf(${1})"],
    ["toLowerCase()", "String · 转小写"],
    ["toUpperCase()", "String · 转大写"],
    ["charAt()", "char · 指定索引字符", "charAt(${1:0})"],
    ["matches()", "boolean · 正则匹配", "matches(${1})"],
    ["getBytes()", "byte[] · 获取字节数组", "getBytes(StandardCharsets.UTF_8)"],
    ["valueOf()", "static String · 转字符串", "valueOf(${1})"],
    ["format()", "static String · 格式化", 'format("${1:%s}", ${2})'],
    ["join()", "static String · 拼接集合", 'join("${1:,}", ${2})'],
  ]),
  StringBuilder: memberList([
    ["append()", "StringBuilder · 追加", "append(${1})"],
    ["toString()", "String · 转为字符串"],
    ["length()", "int · 当前长度"],
    ["setLength()", "void · 设置/清空长度", "setLength(${1:0})"],
    ["insert()", "StringBuilder · 插入", "insert(${1:0}, ${2})"],
    ["delete()", "StringBuilder · 删除区间", "delete(${1:0}, ${2})"],
    ["reverse()", "StringBuilder · 反转"],
  ]),
  List: memberList([
    ["add()", "boolean · 添加元素", "add(${1})"],
    ["addAll()", "boolean · 批量添加", "addAll(${1})"],
    ["get()", "E · 按索引获取", "get(${1:0})"],
    ["set()", "E · 替换指定位置", "set(${1:0}, ${2})"],
    ["remove()", "E/boolean · 移除元素", "remove(${1})"],
    ["size()", "int · 元素数量"],
    ["isEmpty()", "boolean · 是否为空"],
    ["contains()", "boolean · 是否包含", "contains(${1})"],
    ["clear()", "void · 清空"],
    ["stream()", "Stream<E> · 转为流"],
    ["forEach()", "void · 遍历", "forEach(${1:item} -> {\n    ${2}\n})"],
    ["indexOf()", "int · 查找索引", "indexOf(${1})"],
    ["subList()", "List<E> · 子列表", "subList(${1:0}, ${2})"],
    ["sort()", "void · 排序", "sort(${1})"],
    ["toArray()", "Object[] · 转数组"],
  ]),
  Map: memberList([
    ["get()", "V · 按键取值", "get(${1})"],
    ["getOrDefault()", "V · 取值或默认", "getOrDefault(${1:key}, ${2:defaultVal})"],
    ["put()", "V · 写入键值", "put(${1:key}, ${2:val})"],
    ["putAll()", "void · 批量写入", "putAll(${1})"],
    ["putIfAbsent()", "V · 不存在时写入", "putIfAbsent(${1:key}, ${2:val})"],
    ["computeIfAbsent()", "V · 懒初始化写入", "computeIfAbsent(${1:key}, k -> ${2})"],
    ["containsKey()", "boolean · 含指定键", "containsKey(${1})"],
    ["containsValue()", "boolean · 含指定值", "containsValue(${1})"],
    ["remove()", "V · 移除键", "remove(${1})"],
    ["keySet()", "Set<K> · 键集合"],
    ["values()", "Collection<V> · 值集合"],
    ["entrySet()", "Set<Entry<K,V>> · 键值对集合"],
    ["size()", "int · 数量"],
    ["isEmpty()", "boolean · 是否为空"],
    ["forEach()", "void · 遍历", "forEach((${1:k}, ${2:v}) -> {\n    ${3}\n})"],
    ["clear()", "void · 清空"],
  ]),
  Set: memberList([
    ["add()", "boolean · 添加", "add(${1})"],
    ["addAll()", "boolean · 批量添加", "addAll(${1})"],
    ["contains()", "boolean · 包含", "contains(${1})"],
    ["remove()", "boolean · 移除", "remove(${1})"],
    ["size()", "int · 大小"],
    ["isEmpty()", "boolean · 是否为空"],
    ["stream()", "Stream<E> · 转为流"],
    ["clear()", "void · 清空"],
  ]),
  Optional: memberList([
    ["of()", "static Optional · 非空包装", "of(${1})"],
    ["ofNullable()", "static Optional · 可空包装", "ofNullable(${1})"],
    ["empty()", "static Optional · 空实例"],
    ["isPresent()", "boolean · 是否有值"],
    ["isEmpty()", "boolean · 是否为空"],
    ["get()", "T · 取值"],
    ["orElse()", "T · 无值默认", "orElse(${1})"],
    ["orElseGet()", "T · 懒计算默认", "orElseGet(() -> ${1})"],
    ["orElseThrow()", "T · 无值抛异常", "orElseThrow(() -> ${1})"],
    ["map()", "Optional<U> · 映射", "map(${1})"],
    ["flatMap()", "Optional<U> · 扁平映射", "flatMap(${1})"],
    ["filter()", "Optional<T> · 过滤", "filter(${1})"],
    ["ifPresent()", "void · 有值时消费", "ifPresent(${1})"],
  ]),
  Stream: memberList([
    ["filter()", "Stream<T> · 过滤", "filter(${1:it} -> ${2})"],
    ["map()", "Stream<R> · 映射", "map(${1:it} -> ${2})"],
    ["flatMap()", "Stream<R> · 扁平映射", "flatMap(${1})"],
    ["collect()", "R · 收集结果", "collect(Collectors.toList())"],
    ["toList()", "List<T> · 收集为列表 (JDK16+)"],
    ["forEach()", "void · 遍历消费", "forEach(${1})"],
    ["findFirst()", "Optional<T> · 首个元素"],
    ["anyMatch()", "boolean · 任一匹配", "anyMatch(${1})"],
    ["allMatch()", "boolean · 全部匹配", "allMatch(${1})"],
    ["noneMatch()", "boolean · 全不匹配", "noneMatch(${1})"],
    ["distinct()", "Stream<T> · 去重"],
    ["sorted()", "Stream<T> · 排序"],
    ["limit()", "Stream<T> · 截断前 N 条", "limit(${1:10})"],
    ["count()", "long · 计数"],
  ]),
  System: memberList([
    ["out.println()", "标准输出换行", "out.println(${1})"],
    ["out", "PrintStream · 标准输出"],
    ["err.println()", "错误输出换行", "err.println(${1})"],
    ["currentTimeMillis()", "long · 当前毫秒时间戳"],
    ["nanoTime()", "long · 高精度纳秒计时"],
    ["getProperty()", "String · 读取系统属性", 'getProperty("${1}")'],
    ["getenv()", "String · 读取环境变量", 'getenv("${1}")'],
    ["arraycopy()", "void · 数组拷贝", "arraycopy(${1:src}, 0, ${2:dest}, 0, ${3:len})"],
    ["lineSeparator()", "String · 系统换行符"],
  ]),
  Objects: memberList([
    ["nonNull()", "boolean · 非空判断", "nonNull(${1})"],
    ["isNull()", "boolean · 为空判断", "isNull(${1})"],
    ["equals()", "boolean · 空安全相等", "equals(${1}, ${2})"],
    ["requireNonNull()", "T · 非空断言", "requireNonNull(${1})"],
    ["hash()", "int · 组合哈希", "hash(${1})"],
    ["toString()", "String · 空安全转串", "toString(${1}, \"\")"],
  ]),
  Collections: memberList([
    ["emptyList()", "List<T> · 空不可变列表"],
    ["emptyMap()", "Map<K,V> · 空不可变映射"],
    ["emptySet()", "Set<T> · 空不可变集合"],
    ["singletonList()", "List<T> · 单元素列表", "singletonList(${1})"],
    ["unmodifiableList()", "List<T> · 只读视图", "unmodifiableList(${1})"],
    ["sort()", "void · 排序", "sort(${1})"],
    ["reverse()", "void · 反转", "reverse(${1})"],
  ]),
  Arrays: memberList([
    ["asList()", "List<T> · 数组转列表", "asList(${1})"],
    ["stream()", "Stream<T> · 数组转流", "stream(${1})"],
    ["sort()", "void · 排序", "sort(${1})"],
    ["copyOf()", "T[] · 拷贝数组", "copyOf(${1}, ${2})"],
    ["equals()", "boolean · 数组相等", "equals(${1}, ${2})"],
    ["toString()", "String · 数组格式化", "toString(${1})"],
  ]),
  Collectors: memberList([
    ["toList()", "Collector · 收集为 List"],
    ["toSet()", "Collector · 收集为 Set"],
    ["toMap()", "Collector · 收集为 Map", "toMap(${1:k}, ${2:v})"],
    ["joining()", "Collector · 拼接字符串", 'joining("${1:,}")'],
    ["groupingBy()", "Collector · 分组", "groupingBy(${1})"],
    ["counting()", "Collector · 分组计数"],
  ]),
  StringUtils: memberList([
    ["isBlank()", "boolean · 空或纯空白", "isBlank(${1})"],
    ["isNotBlank()", "boolean · 非空白", "isNotBlank(${1})"],
    ["isEmpty()", "boolean · null 或空串", "isEmpty(${1})"],
    ["isNotEmpty()", "boolean · 非空串", "isNotEmpty(${1})"],
    ["equals()", "boolean · 空安全相等", "equals(${1}, ${2})"],
    ["trim()", "String · 空安全去空白", "trim(${1})"],
    ["join()", "String · 拼接", 'join(${1}, "${2:,}")'],
    ["split()", "String[] · 分割", 'split(${1}, "${2:,}")'],
    ["defaultIfBlank()", "String · 空白默认值", "defaultIfBlank(${1}, ${2})"],
  ]),
  Math: memberList([
    ["max()", "较大值", "max(${1}, ${2})"],
    ["min()", "较小值", "min(${1}, ${2})"],
    ["abs()", "绝对值", "abs(${1})"],
    ["round()", "四舍五入", "round(${1})"],
    ["floor()", "向下取整", "floor(${1})"],
    ["ceil()", "向上取整", "ceil(${1})"],
    ["pow()", "幂运算", "pow(${1}, ${2})"],
    ["sqrt()", "平方根", "sqrt(${1})"],
  ]),
  LocalDate: memberList([
    ["now()", "LocalDate · 当前日期"],
    ["of()", "LocalDate · 构造日期", "of(${1:2026}, ${2:1}, ${3:1})"],
    ["parse()", "LocalDate · 解析日期", "parse(${1})"],
    ["format()", "String · 格式化", "format(${1})"],
  ]),
  LocalDateTime: memberList([
    ["now()", "LocalDateTime · 当前日期时间"],
    ["of()", "LocalDateTime · 构造", "of(${1})"],
    ["parse()", "LocalDateTime · 解析", "parse(${1})"],
    ["format()", "String · 格式化", "format(${1})"],
  ]),
  UUID: memberList([["randomUUID()", "UUID · 生成随机 UUID"]]),
  Files: memberList([
    ["readString()", "String · 读取文本", "readString(${1})"],
    ["writeString()", "Path · 写入文本", "writeString(${1:path}, ${2:content})"],
    ["exists()", "boolean · 路径存在", "exists(${1})"],
    ["createDirectories()", "Path · 递归创建目录", "createDirectories(${1})"],
    ["deleteIfExists()", "boolean · 存在则删除", "deleteIfExists(${1})"],
  ]),
  Logger: memberList([
    ["info()", "INFO 日志", 'info("${1}")'],
    ["warn()", "WARN 日志", 'warn("${1}")'],
    ["error()", "ERROR 日志", 'error("${1}", ${2:e})'],
    ["debug()", "DEBUG 日志", 'debug("${1}")'],
  ]),
};
// 常见子类与别名复用同一套成员清单
JAVA_MEMBERS.ArrayList = JAVA_MEMBERS.List;
JAVA_MEMBERS.LinkedList = JAVA_MEMBERS.List;
JAVA_MEMBERS.Collection = JAVA_MEMBERS.List;
JAVA_MEMBERS.HashMap = JAVA_MEMBERS.Map;
JAVA_MEMBERS.LinkedHashMap = JAVA_MEMBERS.Map;
JAVA_MEMBERS.ConcurrentHashMap = JAVA_MEMBERS.Map;
JAVA_MEMBERS.TreeMap = JAVA_MEMBERS.Map;
JAVA_MEMBERS.HashSet = JAVA_MEMBERS.Set;
JAVA_MEMBERS.StringBuffer = JAVA_MEMBERS.StringBuilder;
JAVA_MEMBERS.log = JAVA_MEMBERS.Logger;
JAVA_MEMBERS.logger = JAVA_MEMBERS.Logger;

// ==================== JS / TS / Vue 词典 ====================

const JS_KEYWORDS = kwList([
  "const", "let", "var", "function", "async", "await", "return", "export", "import", "from",
  "default", "class", "extends", "new", "this", "super", "if", "else", "switch", "case",
  "break", "continue", "for", "of", "in", "while", "do", "try", "catch", "finally", "throw",
  "typeof", "instanceof", "void", "delete", "yield", "true", "false", "null", "undefined",
]);

const TS_EXTRA_KEYWORDS = kwList([
  "interface", "type", "enum", "implements", "readonly", "private", "public", "protected",
  "abstract", "override", "namespace", "declare", "as", "satisfies", "keyof", "infer",
  "is", "string", "number", "boolean", "bigint", "symbol", "any", "unknown", "never", "object",
], "TS 关键字");

const JS_TYPES = typeList([
  "Promise", "Array", "Object", "Map", "Set", "WeakMap", "WeakSet", "Date", "RegExp", "Error",
  "TypeError", "JSON", "Math", "Number", "String", "Boolean", "Symbol", "Uint8Array",
  "URL", "URLSearchParams", "FormData", "Headers", "Response", "AbortController",
  "console", "window", "document", "navigator", "localStorage", "sessionStorage",
  "fetch", "setTimeout", "clearTimeout", "setInterval", "clearInterval", "requestAnimationFrame",
  "Record", "Partial", "Required", "Pick", "Omit", "Readonly", "ReturnType", "Awaited",
  "ref", "reactive", "computed", "watch", "watchEffect", "onMounted", "onUnmounted",
  "nextTick", "defineProps", "defineEmits", "defineAsyncComponent", "markRaw",
], "内建 / Vue");

const JS_SNIPPETS: RichItem[] = [
  { label: "clg", type: "text", detail: "console.log()", apply: "console.log(${1});", isSnippet: true, boost: 18 },
  { label: "log", type: "text", detail: "console.log()", apply: "console.log(${1});", isSnippet: true, boost: 16 },
  { label: "fn", type: "text", detail: "function 函数", apply: "function ${1:name}(${2}) {\n  ${3}\n}", isSnippet: true, boost: 15 },
  { label: "afn", type: "text", detail: "async function", apply: "async function ${1:name}(${2}) {\n  ${3}\n}", isSnippet: true, boost: 15 },
  { label: "imp", type: "text", detail: "import 语句", apply: 'import { ${2} } from "${1}";', isSnippet: true, boost: 15 },
  { label: "forof", type: "text", detail: "for...of 循环", apply: "for (const ${1:item} of ${2:items}) {\n  ${3}\n}", isSnippet: true, boost: 15 },
  { label: "tryc", type: "text", detail: "try-catch 块", apply: "try {\n  ${1}\n} catch (${2:err}) {\n  ${3}\n}", isSnippet: true, boost: 15 },
];

const JS_MEMBERS: Record<string, RichItem[]> = {
  console: memberList([
    ["log()", "输出日志", "log(${1})"],
    ["warn()", "警告日志", "warn(${1})"],
    ["error()", "错误日志", "error(${1})"],
    ["info()", "信息日志", "info(${1})"],
    ["table()", "表格展示", "table(${1})"],
    ["time()", "开始计时", 'time("${1}")'],
    ["timeEnd()", "结束计时", 'timeEnd("${1}")'],
  ]),
  Object: memberList([
    ["keys()", "string[] · 键数组", "keys(${1})"],
    ["values()", "T[] · 值数组", "values(${1})"],
    ["entries()", "[k, v][] · 键值数组", "entries(${1})"],
    ["assign()", "对象合并", "assign({}, ${1})"],
    ["freeze()", "冻结对象", "freeze(${1})"],
    ["fromEntries()", "键值数组转对象", "fromEntries(${1})"],
  ]),
  Array: memberList([
    ["isArray()", "boolean · 判断数组", "isArray(${1})"],
    ["from()", "类数组转数组", "from(${1})"],
    ["map()", "映射新数组", "map((${1:x}) => ${2})"],
    ["filter()", "过滤新数组", "filter((${1:x}) => ${2})"],
    ["find()", "查找首项", "find((${1:x}) => ${2})"],
    ["some()", "任一满足", "some((${1:x}) => ${2})"],
    ["every()", "全部满足", "every((${1:x}) => ${2})"],
    ["reduce()", "归约", "reduce((${1:acc}, ${2:cur}) => ${3}, ${4:0})"],
    ["forEach()", "遍历", "forEach((${1:x}) => {\n  ${2}\n})"],
    ["includes()", "包含元素", "includes(${1})"],
    ["push()", "尾部追加", "push(${1})"],
    ["slice()", "切片拷贝", "slice(${1:0}, ${2})"],
    ["join()", "拼接字符串", 'join("${1:,}")'],
    ["length", "number · 长度"],
  ]),
  JSON: memberList([
    ["parse()", "解析 JSON 字符串", "parse(${1})"],
    ["stringify()", "序列化为 JSON", "stringify(${1}, null, 2)"],
  ]),
  Promise: memberList([
    ["all()", "并发等待全部", "all([${1}])"],
    ["allSettled()", "并发等待全部完成", "allSettled([${1}])"],
    ["race()", "竞速返回首个", "race([${1}])"],
    ["resolve()", "已兑现 Promise", "resolve(${1})"],
    ["reject()", "已拒绝 Promise", "reject(${1})"],
  ]),
  Math: JAVA_MEMBERS.Math,
  document: memberList([
    ["querySelector()", "查找首个元素", 'querySelector("${1}")'],
    ["querySelectorAll()", "查找所有元素", 'querySelectorAll("${1}")'],
    ["getElementById()", "按 ID 查找", 'getElementById("${1}")'],
    ["createElement()", "创建元素", 'createElement("${1:div}")'],
    ["addEventListener()", "监听事件", 'addEventListener("${1:click}", ${2})'],
  ]),
  localStorage: memberList([
    ["getItem()", "读取项", 'getItem("${1}")'],
    ["setItem()", "写入项", 'setItem("${1}", ${2})'],
    ["removeItem()", "删除项", 'removeItem("${1}")'],
    ["clear()", "清空"],
  ]),
};

// ==================== 其他语言词典（Python / SQL / XML-Maven / HTML / CSS / Rust / C++ / Shell） ====================

function template(label: string, detail: string, apply: string): RichItem {
  return { label, type: "text", detail, apply, isSnippet: true, boost: 18 };
}

const GO_ITEMS: RichItem[] = [
  ...kwList(["package", "import", "func", "var", "const", "type", "struct", "interface", "map", "chan",
    "go", "defer", "select", "case", "default", "fallthrough", "range", "return", "for", "break", "continue",
    "switch", "if", "else", "goto", "nil", "true", "false", "make", "append", "len", "cap", "close"], "Go"),
  template("gomain", "Go 程序入口", "package main\n\nfunc main() {\n\t${1}\n}"),
  template("iferr", "Go 错误处理", "if err != nil {\n\t${1:return err}\n}"),
  template("gofunc", "Go 函数", "func ${1:Name}(${2}) ${3:error} {\n\t${4:return nil}\n}"),
  template("gotest", "Go 测试函数", "func Test${1:Example}(t *testing.T) {\n\t${2}\n}"),
];

const VUE_SNIPPETS = [
  template("vuesfc", "Vue 3 单文件组件", '<script setup lang="ts">\n${1}\n</script>\n\n<template>\n\t<div>${2}</div>\n</template>\n\n<style scoped>\n${3}\n</style>'),
  template("vprops", "Vue 组件属性", "const props = defineProps<{ ${1:title}: ${2:string} }>()"),
  template("vemits", "Vue 组件事件", "const emit = defineEmits<{ ${1:change}: [value: ${2:string}] }>()"),
];

const REACT_SNIPPETS = [
  template("rfc", "React 函数组件", "export default function ${1:Component}() {\n\treturn <div>${2}</div>;\n}"),
  template("rstate", "React 状态", "const [${1:value}, ${2:setValue}] = useState(${3:null});"),
  template("reffect", "React 副作用和清理", "useEffect(() => {\n\t${1}\n\treturn () => {\n\t\t${2}\n\t};\n}, [${3}]);"),
];

const PY_ITEMS: RichItem[] = [
  template("fastapi", "FastAPI 服务入口", 'from fastapi import FastAPI\n\napp = FastAPI()\n\n@app.get("/${1:health}")\nasync def ${2:health}():\n    return {"status": "ok"}'),
  template("pytest", "pytest 测试函数", "def test_${1:example}():\n    assert ${2:result} == ${3:expected}"),
  ...kwList([
    "def", "class", "return", "yield", "import", "from", "as", "if", "elif", "else", "for",
    "while", "break", "continue", "pass", "try", "except", "finally", "raise", "with", "lambda",
    "async", "await", "and", "or", "not", "in", "is", "None", "True", "False", "global", "nonlocal", "match", "case",
  ]),
  ...typeList([
    "str", "int", "float", "bool", "list", "dict", "set", "tuple", "bytes", "object",
    "Exception", "ValueError", "TypeError", "KeyError", "RuntimeError", "Path",
    "Optional", "List", "Dict", "Set", "Tuple", "Any", "Callable", "dataclass",
    "print", "len", "range", "enumerate", "zip", "isinstance", "sorted", "reversed", "open", "sum", "min", "max",
  ], "Python 内建"),
  { label: "ifmain", type: "text", detail: "脚本入口模板", apply: 'if __name__ == "__main__":\n    ${1:main()}', isSnippet: true, boost: 18 },
  { label: "def", type: "text", detail: "函数模板", apply: "def ${1:func}(${2}):\n    ${3:pass}", isSnippet: true, boost: 12 },
];

const SQL_ITEMS: RichItem[] = [
  ...kwList([
    "SELECT", "FROM", "WHERE", "AND", "OR", "NOT", "IN", "EXISTS", "BETWEEN", "LIKE",
    "IS NULL", "IS NOT NULL", "JOIN", "LEFT JOIN", "RIGHT JOIN", "INNER JOIN", "ON",
    "GROUP BY", "HAVING", "ORDER BY", "ASC", "DESC", "LIMIT", "OFFSET", "DISTINCT",
    "INSERT INTO", "VALUES", "UPDATE", "SET", "DELETE FROM", "CREATE TABLE", "ALTER TABLE",
    "DROP TABLE", "UNION", "UNION ALL", "CASE WHEN", "THEN", "ELSE", "END", "AS",
    "COUNT", "SUM", "AVG", "MIN", "MAX", "COALESCE", "IFNULL", "CAST", "NOW",
  ], "SQL"),
  { label: "sel", type: "text", detail: "SELECT 查询模板", apply: "SELECT ${1:*}\nFROM ${2:table_name}\nWHERE ${3:1 = 1};", isSnippet: true, boost: 18 },
  { label: "upd", type: "text", detail: "UPDATE 更新模板", apply: "UPDATE ${1:table_name}\nSET ${2:col} = ${3:val}\nWHERE ${4:id = 1};", isSnippet: true, boost: 16 },
  { label: "ins", type: "text", detail: "INSERT 插入模板", apply: "INSERT INTO ${1:table_name} (${2:cols})\nVALUES (${3:vals});", isSnippet: true, boost: 16 },
];

const MAVEN_XML_ITEMS: RichItem[] = [
  { label: "dep", type: "text", detail: "Maven <dependency> 模板", apply: "<dependency>\n    <groupId>${1}</groupId>\n    <artifactId>${2}</artifactId>\n    <version>${3}</version>\n</dependency>", isSnippet: true, boost: 22 },
  { label: "excl", type: "text", detail: "Maven <exclusion> 模板", apply: "<exclusion>\n    <groupId>${1}</groupId>\n    <artifactId>${2}</artifactId>\n</exclusion>", isSnippet: true, boost: 20 },
  { label: "plugin", type: "text", detail: "Maven <plugin> 模板", apply: "<plugin>\n    <groupId>${1}</groupId>\n    <artifactId>${2}</artifactId>\n    <version>${3}</version>\n</plugin>", isSnippet: true, boost: 18 },
  ...kwList([
    "project", "parent", "groupId", "artifactId", "version", "packaging", "name",
    "properties", "dependencies", "dependency", "dependencyManagement", "exclusions",
    "exclusion", "scope", "optional", "build", "plugins", "plugin", "configuration",
    "executions", "execution", "profiles", "profile", "modules", "module", "resources",
  ], "Maven POM"),
];

const HTML_VUE_ITEMS: RichItem[] = [
  ...kwList([
    "v-if", "v-else-if", "v-else", "v-for", "v-show", "v-model", "v-bind", "v-on", "v-html", "v-slot",
    "class", "style", "template", "script", "div", "span", "button", "input", "select", "option",
    "table", "thead", "tbody", "tr", "td", "th", "form", "label", "section", "header", "footer",
  ], "HTML / Vue"),
];

const CSS_ITEMS: RichItem[] = kwList([
  "display", "flex", "flex-direction", "align-items", "justify-content", "flex-wrap", "gap",
  "grid", "grid-template-columns", "position", "relative", "absolute", "fixed", "sticky",
  "width", "height", "min-width", "max-width", "min-height", "max-height", "padding", "margin",
  "border", "border-radius", "background", "color", "font-size", "font-weight", "font-family",
  "line-height", "overflow", "overflow-x", "overflow-y", "text-overflow", "white-space",
  "transition", "transform", "opacity", "box-shadow", "z-index", "cursor", "pointer-events",
  "user-select", "contain", "content-visibility",
], "CSS 属性");

const RUST_ITEMS: RichItem[] = [
  ...kwList([
    "fn", "let", "mut", "const", "pub", "struct", "enum", "trait", "impl", "for", "while",
    "loop", "if", "else", "match", "return", "break", "continue", "use", "mod", "crate",
    "self", "Self", "super", "async", "await", "move", "ref", "where", "type", "unsafe", "true", "false",
  ]),
  ...typeList([
    "String", "str", "Vec", "Option", "Result", "Some", "None", "Ok", "Err", "Box", "Arc",
    "Rc", "Mutex", "RwLock", "HashMap", "HashSet", "BTreeMap", "Path", "PathBuf",
    "usize", "isize", "u8", "u16", "u32", "u64", "i32", "i64", "f32", "f64", "bool",
  ], "Rust std"),
];

const CPP_ITEMS: RichItem[] = [
  ...kwList([
    "auto", "const", "constexpr", "static", "inline", "virtual", "override", "final",
    "class", "struct", "enum", "namespace", "using", "template", "typename", "public",
    "private", "protected", "return", "if", "else", "for", "while", "switch", "case",
    "break", "continue", "try", "catch", "throw", "new", "delete", "nullptr", "true", "false",
    "void", "int", "long", "double", "float", "char", "bool", "size_t", "include",
  ]),
  ...typeList(["std", "string", "vector", "map", "unordered_map", "set", "unique_ptr", "shared_ptr", "optional"], "C++ STL"),
];

const SHELL_ITEMS: RichItem[] = kwList([
  "if", "then", "else", "elif", "fi", "for", "in", "do", "done", "while", "case", "esac",
  "function", "local", "export", "echo", "printf", "exit", "return", "set", "cd", "pwd",
  "grep", "awk", "sed", "find", "xargs", "curl", "tar", "chmod", "mkdir",
], "Shell");

// ==================== 当前文档零延迟词法与变量类型缓存 ====================

interface BufferScan {
  words: string[];
  /** 变量名 -> 推断出的短类型名（如 list -> List, sb -> StringBuilder） */
  varTypes: Map<string, string>;
  /** 当前文件内部定义的方法/字段（供 this. 联想） */
  ownMembers: RichItem[];
  /** import 引入的短类名 */
  imports: Set<string>;
}

const docScanCache = new WeakMap<Text, { lang: LangGroup; scan: BufferScan }>();

/** 仅扫描光标附近至多 64KB（覆盖绝大多数完整文件，且超长生成文件也能 <2ms 返回） */
function scanDocument(doc: Text, lang: LangGroup, cursorPos: number): BufferScan {
  const hit = docScanCache.get(doc);
  if (hit && hit.lang === lang) return hit.scan;

  const total = doc.length;
  const text =
    total <= 65_536
      ? doc.toString()
      : doc.sliceString(Math.max(0, cursorPos - 32_768), Math.min(total, cursorPos + 32_768));

  const wordsSet = new Set<string>();
  const varTypes = new Map<string, string>();
  const ownMembers: RichItem[] = [];
  const ownSeen = new Set<string>();
  const imports = new Set<string>();

  // 1) 提取标识符（跳过 1 字符噪音与纯数字）
  const wordRe = /\b[A-Za-z_$][A-Za-z0-9_$]{1,60}\b/g;
  let m: RegExpExecArray | null;
  while ((m = wordRe.exec(text)) !== null) {
    wordsSet.add(m[0]);
    if (wordsSet.size >= 800) break;
  }

  // 2) 语言感知的简单类型/成员/import 推断
  if (lang === "java") {
    for (const im of text.matchAll(/^\s*import\s+(?:static\s+)?[\w.]+\.([A-Z][\w$]*)\s*;/gm)) {
      imports.add(im[1]);
    }
    // 匹配字段、参数与局部变量声明：List<User> users / private String name / final Map<K,V> map
    for (const vd of text.matchAll(
      /\b([A-Z][A-Za-z0-9_$]*)(?:\s*<[^;\n{}()=]{1,48}>)?(?:\[\])?\s+([a-z_$][A-Za-z0-9_$]*)\s*(?:[=,;):])/g,
    )) {
      const ty = vd[1];
      const name = vd[2];
      if (name !== "new" && name !== "return" && name !== "extends" && name !== "implements") {
        varTypes.set(name, ty);
      }
    }
    // 当前类成员（供 this. 联想）
    for (const fm of text.matchAll(
      /^\s*(?:public|private|protected)\s+(?:static\s+)?(?:final\s+)?[\w$<>,\[\]? ]+?\s+([a-z_$][\w$]*)\s*(\([^)]*\))?/gm,
    )) {
      const name = fm[1];
      if (ownSeen.has(name)) continue;
      ownSeen.add(name);
      const isMethod = !!fm[2];
      ownMembers.push({
        label: isMethod ? `${name}()` : name,
        type: isMethod ? "method" : "property",
        detail: isMethod ? "当前类方法" : "当前类字段",
        apply: isMethod ? `${name}(${fm[2] === "()" ? "" : "${1}"})` : name,
        isSnippet: isMethod && fm[2] !== "()",
      });
    }
  } else if (lang === "js" || lang === "ts") {
    for (const vd of text.matchAll(/\b(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::\s*([A-Z][\w$]*)|=\s*(?:\[|new\s+([A-Z][\w$]*)))/g)) {
      const name = vd[1];
      const ty = vd[2] || vd[3] || (vd[0].includes("[") ? "Array" : "");
      if (ty) varTypes.set(name, ty);
    }
  }

  const scan: BufferScan = {
    words: [...wordsSet],
    varTypes,
    ownMembers,
    imports,
  };
  if (total <= 65_536) {
    docScanCache.set(doc, { lang, scan });
  }
  return scan;
}

// ==================== 匹配与上下文打分 ====================

/**
 * 匹配打分：返回值越小越靠前，null 表示不匹配。
 *  - 0: 大小写完全一致的前缀（St -> String 优于 stop）
 *  - 1: 忽略大小写前缀（st -> String / static）
 *  - 2: 驼峰首字母缩写（SB -> StringBuilder / NPE -> NullPointerException / gYO -> getYearOfDate）
 *  - 3: 词边界包含
 *  - 4: 普通包含
 */
export function matchScore(candidate: string, query: string): number | null {
  if (!query) return 1;
  if (candidate.startsWith(query)) return 0;
  const cl = candidate.toLowerCase();
  const ql = query.toLowerCase();
  if (cl.startsWith(ql)) return 1;

  // 驼峰首字母/下划线分词首字母匹配
  if (query.length >= 2) {
    const initials: string[] = [];
    for (let i = 0; i < candidate.length; i++) {
      const ch = candidate[i];
      if (
        i === 0 ||
        (ch >= "A" && ch <= "Z" && candidate[i - 1] >= "a" && candidate[i - 1] <= "z") ||
        candidate[i - 1] === "_" ||
        candidate[i - 1] === "-"
      ) {
        initials.push(ch.toLowerCase());
      }
    }
    const initStr = initials.join("");
    if (initStr.startsWith(ql)) return 2;
  }

  const idx = cl.indexOf(ql);
  if (idx > 0) {
    const prev = candidate[idx - 1];
    const cur = candidate[idx];
    if (prev === "_" || prev === "-" || (cur >= "A" && cur <= "Z")) return 3;
    return 4;
  }
  return null;
}

function langStaticItems(lang: LangGroup, filePath: string): RichItem[] {
  switch (lang) {
    case "java":
      return [...JAVA_SNIPPETS, ...JAVA_TYPES, ...JAVA_KEYWORDS];
    case "go":
      return GO_ITEMS;
    case "ts":
    case "js": {
      const components = /\.[jt]sx$/i.test(filePath) ? REACT_SNIPPETS : [];
      return [...components, ...JS_SNIPPETS, ...JS_TYPES, ...JS_KEYWORDS, ...(lang === "ts" ? TS_EXTRA_KEYWORDS : [])];
    }
    case "py":
      return PY_ITEMS;
    case "sql":
      return SQL_ITEMS;
    case "xml":
      return /pom\.xml$/i.test(filePath) ? MAVEN_XML_ITEMS : MAVEN_XML_ITEMS.slice(3);
    case "html":
      return [...(/\.vue$/i.test(filePath) ? VUE_SNIPPETS : []), ...HTML_VUE_ITEMS, ...JS_KEYWORDS];
    case "css":
      return CSS_ITEMS;
    case "rust":
      return RUST_ITEMS;
    case "cpp":
      return CPP_ITEMS;
    case "shell":
      return SHELL_ITEMS;
    default:
      return [];
  }
}

/** 判断光标前是否刚输入了「期望类型名」的位置（如 `public `, `new `, `extends `, `: `, `<`） */
export function expectsTypePosition(beforeWord: string): boolean {
  return /(?:^|[\s(,])(?:public|private|protected|static|final|abstract|synchronized|new|extends|implements|throws|instanceof|catch\s*\(|return\s+new)\s+$|[:<,]\s*$/.test(
    beforeWord,
  );
}

/** 将 RichItem 转为 CodeMirror Completion（支持 snippet tab-stop） */
export function toCmOption(item: RichItem, boost: number): Completion {
  if (item.isSnippet && item.apply) {
    return snippetCompletion(item.apply, {
      label: item.label,
      type: item.type,
      detail: item.detail,
      boost,
    });
  }
  return {
    label: item.label,
    type: item.type,
    detail: item.detail,
    apply: item.apply,
    boost,
  };
}

/**
 * 同步、零 IPC 的语言级 + 缓冲区级联想（处理 `.` 成员、`@` 注解、关键字/类型/模板、当前文件标识符）。
 */
export function collectLocalLanguageOptions(
  ctx: CompletionContext,
  filePath: string,
): { from: number; options: Completion[]; dotMode: boolean; annoMode: boolean; prefix: string; expectsType: boolean } | null {
  const lang = detectLangGroup(filePath);
  const line = ctx.state.doc.lineAt(ctx.pos);
  const linePrefix = line.text.slice(0, ctx.pos - line.from);

  // 1) Java @ 注解联想（输入 @ 立即触发）
  if (lang === "java") {
    const annoMatch = /@[A-Za-z0-9_]*$/.exec(linePrefix);
    if (annoMatch) {
      const q = annoMatch[0];
      const from = ctx.pos - q.length;
      const opts: Completion[] = [];
      for (const item of JAVA_ANNOTATIONS) {
        const sc = q === "@" ? 0 : matchScore(item.label, q);
        if (sc === null) continue;
        opts.push(toCmOption(item, 60 - sc * 10));
      }
      if (opts.length > 0) {
        return { from, options: opts, dotMode: false, annoMode: true, prefix: q, expectsType: false };
      }
    }
  }

  // 2) 点号 `.` 成员联想（支持 System. / Objects. / console. / this. / 局部变量类型推断）
  const dotMatch = /([A-Za-z_$][A-Za-z0-9_$]*)\.\s*([A-Za-z0-9_$]*)$/.exec(linePrefix);
  if (dotMatch) {
    const receiver = dotMatch[1];
    const memberPrefix = dotMatch[2] ?? "";
    const from = ctx.pos - memberPrefix.length;
    const scan = scanDocument(ctx.state.doc, lang, ctx.pos);

    let candidates: RichItem[] = [];
    if (receiver === "this" || receiver === "super") {
      candidates = scan.ownMembers;
    } else if (lang === "java") {
      const resolvedType = JAVA_MEMBERS[receiver] ? receiver : scan.varTypes.get(receiver);
      if (resolvedType && JAVA_MEMBERS[resolvedType]) {
        candidates = JAVA_MEMBERS[resolvedType];
      }
    } else if (lang === "js" || lang === "ts" || lang === "html") {
      const resolvedType = JS_MEMBERS[receiver] ? receiver : scan.varTypes.get(receiver);
      if (resolvedType && JS_MEMBERS[resolvedType]) {
        candidates = JS_MEMBERS[resolvedType];
      }
    }

    if (candidates.length > 0) {
      const opts: Completion[] = [];
      for (const item of candidates) {
        const sc = memberPrefix ? matchScore(item.label, memberPrefix) : 0;
        if (sc === null) continue;
        opts.push(toCmOption(item, 80 - sc * 12));
      }
      if (opts.length > 0) {
        return { from, options: opts, dotMode: true, annoMode: false, prefix: memberPrefix, expectsType: false };
      }
    }
    // 未识别到已知类型但刚敲 `.` 且尚未输入前缀时，避免弹出全库无关词
    if (!memberPrefix && !ctx.explicit) return null;
  }

  // 3) 常规标识符 / 关键字 / 类型 / 模板 / 当前文档词
  const word = ctx.matchBefore(/[\p{L}\p{N}_$][\p{L}\p{N}_$-]*/u);
  if (!word) return null;
  if (word.from === word.to && !ctx.explicit) return null;

  const prefix = ctx.state.sliceDoc(word.from, word.to);
  const beforeWord = line.text.slice(0, word.from - line.from);
  const expectsType = expectsTypePosition(beforeWord);
  const scan = scanDocument(ctx.state.doc, lang, ctx.pos);

  const opts: Completion[] = [];
  const seen = new Set<string>();

  const pushOpt = (label: string, opt: Completion) => {
    if (seen.has(label)) return;
    seen.add(label);
    opts.push(opt);
  };

  // 3a) 语言关键字 / 标准库类型 / 常用模板
  for (const item of langStaticItems(lang, filePath)) {
    const sc = matchScore(item.label, prefix);
    if (sc === null) continue;
    // 精确等长关键字略微降权（但不对模板降权，因为敲完 sout/psvm/fori 正好要展开）
    const exactPenalty = !item.isSnippet && item.label === prefix ? -30 : 0;
    let roleBoost = item.boost ?? 0;
    if (expectsType) {
      if (item.type === "class" || item.type === "interface" || item.type === "type") roleBoost += 35;
      else if (item.type === "keyword") roleBoost += 18;
    } else if (item.type === "keyword") {
      roleBoost += 14;
    } else if (item.type === "class") {
      roleBoost += 10;
    }
    // 大小写完全匹配前缀时强提权（如 public St -> String 绝对排在 static 前）
    const scoreBoost = (4 - sc) * 18 + roleBoost + exactPenalty;
    pushOpt(item.label, toCmOption(item, scoreBoost));
  }

  // 3b) 当前文件 import 类（强相关）
  for (const imp of scan.imports) {
    if (imp === prefix) continue;
    const sc = matchScore(imp, prefix);
    if (sc === null) continue;
    pushOpt(imp, {
      label: imp,
      type: "class",
      detail: "已导入类",
      boost: (4 - sc) * 18 + (expectsType ? 42 : 22),
    });
  }

  // 3c) 当前文件局部变量 / 标识符（未保存也立即可联想）
  for (const w of scan.words) {
    if (w === prefix || seen.has(w)) continue;
    const sc = matchScore(w, prefix);
    if (sc === null) continue;
    const inferred = scan.varTypes.get(w);
    const looksType = /^[A-Z]/.test(w);
    pushOpt(w, {
      label: w,
      type: looksType ? "class" : "variable",
      detail: inferred ? `${inferred} · 本文件` : "本文件",
      boost: (4 - sc) * 14 + (looksType && expectsType ? 28 : 8),
    });
  }

  return {
    from: word.from,
    options: opts,
    dotMode: false,
    annoMode: false,
    prefix,
    expectsType,
  };
}
