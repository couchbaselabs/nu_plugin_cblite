#!/usr/bin/cbm python3
import json

# Read both files
with open('../data/openapi/sg-openapi-updated.json', 'r') as f:
    sg_data = json.load(f)

with open('../data/openapi/appservices-openapi-updated.json', 'r') as f:
    apps_data = json.load(f)

# Track updates
updates_count = 0

# Iterate through appservices paths and update matching sg paths
for path, path_obj in apps_data['paths'].items():
    if path in sg_data['paths']:
        for method, method_obj in path_obj.items():
            if method in sg_data['paths'][path]:
                # Update x-cli-name if present
                if 'x-cli-name' in method_obj:
                    sg_data['paths'][path][method]['x-cli-name'] = method_obj['x-cli-name']
                    updates_count += 1
                    print(f"Updated x-cli-name for {method.upper()} {path}: {method_obj['x-cli-name']}")
                
                # Update x-cli-exclude if present
                if 'x-cli-exclude' in method_obj:
                    sg_data['paths'][path][method]['x-cli-exclude'] = method_obj['x-cli-exclude']
                    updates_count += 1
                    print(f"Updated x-cli-exclude for {method.upper()} {path}: {method_obj['x-cli-exclude']}")

# Write updated sg file
with open('../data/openapi/sg-openapi-updated.json', 'w') as f:
    json.dump(sg_data, f, indent=2)

print(f"\nTotal updates made: {updates_count}")
