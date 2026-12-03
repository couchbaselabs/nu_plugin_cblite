"""Writes model.onnx and tokenizer.json: a tiny text embedder for the tests, standard library only.

The tokenizer is a WordPiece tokenizer (like BERT's) over a 16-token vocabulary. The model has the
inputs of a BERT-style model (input_ids, attention_mask, token_type_ids) and one output,
last_hidden_state [batch, sequence, 16]: a lookup in a table where token i is the unit vector e_i.
So the embedding of a text (mean over its tokens, normalized) is its bag of tokens: texts that share
words are close, which is easy to check, and nothing depends on a real model.
"""
import json
import struct
import sys
from pathlib import Path

VOCAB = [
    "[PAD]", "[UNK]", "[CLS]", "[SEP]",
    "cat", "dog", "sync", "database", "peer", "replicate", "blob", "image", "query", "vector",
    "##s", "##ing",
]
DIM = len(VOCAB)


def varint(n):
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        out.append(b | (0x80 if n else 0))
        if not n:
            return bytes(out)


def field(number, wire_type, payload):
    return varint((number << 3) | wire_type) + payload


def int_field(number, value):
    return field(number, 0, varint(value))


def bytes_field(number, data):
    return field(number, 2, varint(len(data)) + data)


def string_field(number, text):
    return bytes_field(number, text.encode())


def dimension(d):
    # a number is dim_value, a string is dim_param (a symbolic size)
    return int_field(1, d) if isinstance(d, int) else string_field(2, d)


def value_info(name, elem_type, dims):
    shape = b"".join(bytes_field(1, dimension(d)) for d in dims)
    tensor_type = int_field(1, elem_type) + bytes_field(2, shape)
    return string_field(1, name) + bytes_field(2, bytes_field(1, tensor_type))


def float_initializer(name, dims, values):
    data = b"".join(int_field(1, d) for d in dims)
    data += int_field(2, 1)  # FLOAT
    data += bytes_field(4, struct.pack(f"<{len(values)}f", *values))
    data += string_field(8, name)
    return data


def node(op_type, inputs, output):
    return (
        b"".join(string_field(1, i) for i in inputs)
        + string_field(2, output)
        + string_field(3, output + "_node")
        + string_field(4, op_type)
    )


INT64 = 7
FLOAT = 1

table = [1.0 if row == col else 0.0 for row in range(DIM) for col in range(DIM)]  # identity

graph = (
    bytes_field(1, node("Gather", ["embeddings", "input_ids"], "last_hidden_state"))
    + string_field(2, "tiny_embedder")
    + bytes_field(5, float_initializer("embeddings", [DIM, DIM], table))
    + bytes_field(11, value_info("input_ids", INT64, ["batch", "sequence"]))
    + bytes_field(11, value_info("attention_mask", INT64, ["batch", "sequence"]))
    + bytes_field(11, value_info("token_type_ids", INT64, ["batch", "sequence"]))
    + bytes_field(12, value_info("last_hidden_state", FLOAT, ["batch", "sequence", DIM]))
)
model = (
    int_field(1, 8)
    + string_field(2, "cbl-test")
    + bytes_field(7, graph)
    + bytes_field(8, string_field(1, "") + int_field(2, 13))
)


def added(i, content):
    return {"id": i, "content": content, "single_word": False, "lstrip": False, "rstrip": False,
            "normalized": False, "special": True}


def special(i, token):
    return {"id": token, "ids": [i], "tokens": [token]}


single = [{"SpecialToken": {"id": "[CLS]", "type_id": 0}}, {"Sequence": {"id": "A", "type_id": 0}},
          {"SpecialToken": {"id": "[SEP]", "type_id": 0}}]
pair = single + [{"Sequence": {"id": "B", "type_id": 1}}, {"SpecialToken": {"id": "[SEP]", "type_id": 1}}]
tokenizer = {
    "version": "1.0",
    "truncation": None,
    "padding": None,
    "added_tokens": [added(i, t) for i, t in enumerate(VOCAB[:4])],
    "normalizer": {"type": "BertNormalizer", "clean_text": True, "handle_chinese_chars": True,
                   "strip_accents": None, "lowercase": True},
    "pre_tokenizer": {"type": "BertPreTokenizer"},
    "post_processor": {"type": "TemplateProcessing", "single": single, "pair": pair,
                       "special_tokens": {"[CLS]": special(2, "[CLS]"), "[SEP]": special(3, "[SEP]")}},
    "decoder": {"type": "WordPiece", "prefix": "##", "cleanup": True},
    "model": {"type": "WordPiece", "unk_token": "[UNK]", "continuing_subword_prefix": "##",
              "max_input_chars_per_word": 100, "vocab": {t: i for i, t in enumerate(VOCAB)}},
}

target = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent
(target / "model.onnx").write_bytes(model)
(target / "tokenizer.json").write_text(json.dumps(tokenizer, indent=1))
print(f"wrote {target / 'model.onnx'} ({len(model)} bytes) and {target / 'tokenizer.json'}")
