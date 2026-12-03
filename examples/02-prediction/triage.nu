# Example 2: a model called from a query with PREDICTION().
#
# Couchbase Lite can call a registered model from a N1QL query: `PREDICTION(name, {...input...})`
# runs the model on each row, so you can filter and sort on what a model says, right where the data
# is, without exporting it. The plugin registers ONNX models (run with `tract`, on the CPU), which
# fits small models: classifiers, scorers, embedding models. A large LLM is better served by an
# inference server (see example 3); an ONNX *embedding* model, though, can compute the vectors of
# a vector index (example 1).
#
# The model here is a tiny logistic regression made by make_model.py (no dependencies): it scores
# how urgent a support ticket is from [days open, replies, is a VIP customer].
#
#   nu examples/02-prediction/triage.nu        (enterprise edition of the plugin)
#
# It works in ./example-data/prediction (relative to where you run it) and starts by deleting it.

let here = $env.FILE_PWD
let dir = "./example-data/prediction"
rm -rf $dir
mkdir $dir
cbm-env register cbl tickets $dir | ignore
cbm-env use cbl tickets | ignore

# 1. Some tickets.
let tickets = [
    {id: "T-1", title: "Typo in the footer", days_open: 2, replies: 0, vip: 0}
    {id: "T-2", title: "Cannot log in since the upgrade", days_open: 5, replies: 6, vip: 1}
    {id: "T-3", title: "Export is slow", days_open: 12, replies: 3, vip: 0}
    {id: "T-4", title: "Dark mode request", days_open: 30, replies: 1, vip: 0}
    {id: "T-5", title: "Payment fails for one customer", days_open: 3, replies: 9, vip: 1}
    {id: "T-6", title: "Question about pricing", days_open: 1, replies: 0, vip: 1}
]
for t in $tickets { cbl doc upsert $t.id $t | ignore }
print $"(ansi green)1.(ansi reset) stored ($tickets | length) tickets"

# 2. Register the model. Its input is the "input" key of the dictionary given to PREDICTION()
#    (a list of numbers); its output is exposed as `.score`.
cbl prediction register triage --onnx ($here | path join "model.onnx") | print

# 3. Use it in a query: sort by what the model says.
print $"\n(ansi green)Most urgent first:(ansi reset)"
print (cbl query 'SELECT META().id AS id, title, PREDICTION(triage, {"input": [days_open, replies, vip]}).score AS urgency FROM _ ORDER BY urgency DESC'
    | update urgency { |r| $r.urgency | math round --precision 2 })

# 4. ... or filter on it.
print $"\n(ansi green)Only what the model finds urgent \(score above 0.5\):(ansi reset)"
print (cbl query 'SELECT META().id AS id, title FROM _ WHERE PREDICTION(triage, {"input": [days_open, replies, vip]}).score > 0.5 ORDER BY META().id')

# 5. Without a query: what does the model take, and what does it say about one ticket?
print $"\n(ansi green)What the model takes and gives:(ansi reset)"
let info = (cbl model info ($here | path join "model.onnx"))
print ($info.signatures.0.inputs | insert direction "in" | append ($info.signatures.0.outputs | insert direction "out") | select direction name dtype shape)
print $"\n(ansi green)One ticket, 5 days open, 6 replies, a VIP:(ansi reset)"
print (cbl prediction run triage [5 6 1])

# 6. The same model as a LiteRT (.tflite) file, made by make_tflite.py: same numbers. It needs a plugin
#    built with --features litert, so this step is skipped otherwise.
print $"\n(ansi green)The same model with LiteRT:(ansi reset)"
let twin = ($here | path join "model.tflite")
try {
    cbl prediction register triage_litert --tflite $twin | ignore
    print (cbl prediction run triage_litert [5 6 1])
    print (cbl query 'SELECT META().id AS id, PREDICTION(triage_litert, {"input": [days_open, replies, vip]}).score AS urgency FROM _ ORDER BY urgency DESC LIMIT 2'
        | update urgency { |r| $r.urgency | math round --precision 2 })
    cbl prediction unregister triage_litert | ignore
} catch {
    print "(skipped: this plugin is built without the litert feature)"
}

cbl prediction unregister triage | ignore
cbm close | ignore
