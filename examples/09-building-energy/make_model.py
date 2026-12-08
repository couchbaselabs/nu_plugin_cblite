"""Writes model.onnx: a tiny logistic-regression "power anomaly" model for a building meter, with nothing but the standard library.

    anomaly = sigmoid(ratio * 5.0 + extra_kw * 0.04 + outside_c * 0.02 - 8.0)

An ONNX file is a protobuf message; this encodes just the parts a model needs (the graph with a
Gemm and a Sigmoid node, the weights, the input and output shapes). In a real project you export
the model from your framework (PyTorch, scikit-learn, ...) instead.
"""
import struct
import sys
from pathlib import Path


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


def value_info(name, dims):
    shape = b"".join(bytes_field(1, int_field(1, d)) for d in dims)
    tensor_type = int_field(1, 1) + bytes_field(2, shape)  # elem_type FLOAT, shape
    return string_field(1, name) + bytes_field(2, bytes_field(1, tensor_type))


def initializer(name, dims, values):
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


WEIGHTS = [5.0, 0.04, 0.02]  # ratio (recent / usual draw), extra_kw (recent - usual), outside_c
BIAS = -8.0

graph = (
    bytes_field(1, node("Gemm", ["input", "weights", "bias"], "logit"))
    + bytes_field(1, node("Sigmoid", ["logit"], "output"))
    + string_field(2, "power_anomaly")
    + bytes_field(5, initializer("weights", [3, 1], WEIGHTS))
    + bytes_field(5, initializer("bias", [1], [BIAS]))
    + bytes_field(11, value_info("input", [1, 3]))
    + bytes_field(12, value_info("output", [1, 1]))
)

model = (
    int_field(1, 8)  # ir_version
    + string_field(2, "cbl-example")
    + bytes_field(7, graph)
    + bytes_field(8, string_field(1, "") + int_field(2, 13))  # opset 13
)

target = Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).with_name("model.onnx"))
target.write_bytes(model)
print(f"wrote {target} ({len(model)} bytes)")
