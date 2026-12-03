"""Writes model.tflite: the same tiny logistic regression as model.onnx (make_model.py), as a LiteRT model.

It needs TensorFlow (pip install tensorflow) only to *write* the model; running it needs nothing but the
plugin built with --features litert:

    python make_tflite.py

urgency = sigmoid(days_open * 0.05 + replies * 0.35 + vip * 1.20 - 3.0)
"""
import os
import tensorflow as tf


class Triage(tf.Module):
    @tf.function(input_signature=[tf.TensorSpec([1, 3], tf.float32)])
    def __call__(self, x):
        weights = tf.constant([[0.05], [0.35], [1.20]])  # days_open, replies, vip
        return tf.sigmoid(tf.matmul(x, weights) + tf.constant([-3.0]))


model = Triage()
converter = tf.lite.TFLiteConverter.from_concrete_functions([model.__call__.get_concrete_function()], model)
path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "model.tflite")
with open(path, "wb") as f:
    f.write(converter.convert())
print("wrote", path)
