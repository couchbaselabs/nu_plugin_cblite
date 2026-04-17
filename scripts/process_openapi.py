#!/usr/bin/cbm python3

import json
import sys

def process_openapi(input_file, output_file):
    # Load the OpenAPI JSON
    with open(input_file, 'r', encoding='utf-8') as f:
        data = json.load(f)

    # Extract paths
    paths = data.get('paths', {})

    # Process each path
    for path_name, path_info in paths.items():
        # Get path-level parameters if they exist
        path_params = path_info.get('parameters', [])

        # Remove parameters from path_info for processing methods
        if 'parameters' in path_info:
            del path_info['parameters']

        print(path_info.items())
        # Process each method in the path
        for method_name, method_details in path_info.items():
            # Get existing parameters from method (if any)
            if method_name in ["get","post","put","head","delete","patch","connect","options","trace"]:
                method_params = method_details.get('parameters', [])

                # If there are path parameters, prepend them to method parameters
                if path_params:
                    combined_params = path_params[:] + method_params
                    method_details['parameters'] = combined_params

    # Save the modified data
    with open(output_file, 'w', encoding='utf-8') as f:
        json.dump(data, f, indent=2, ensure_ascii=False)

if __name__ == "__main__":

    if len(sys.argv) > 1:
        input_file = sys.argv[1]
    if len(sys.argv) > 2:
        output_file = sys.argv[2]

    process_openapi(input_file, output_file)
    print(f"Processed OpenAPI file. Saved as '{output_file}'")
