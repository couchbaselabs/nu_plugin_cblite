# CouchbaseLite Plugin Integration Tests

This directory contains comprehensive integration tests for the CouchbaseLite Nushell plugin.

## Test Coverage

The integration test (`integration_test.nu`) covers all the scenarios specified in the requirements:

### ✅ Plugin Lifecycle
- **Plugin Initialization**: `cbl init` and status verification
- **Plugin Status**: `cbl status` checks
- **Plugin Closure**: `cbl close` and final status verification

### ✅ Database Operations
- **Database Creation**: Create memory and memory2 databases
- **Database Existence**: `cbl-db exists` verification
- **Database Deletion**: `cbl-db delete` operations
- **Database Structure**: Export/import schema operations

### ✅ Schema Management
- **Scope Creation**: Create `semcache` and `rag` scopes
- **Collection Creation**:
  - `query` collection in `semcache` scope
  - `conversations` collection in `rag` scope
  - `documentation` collection in `rag` scope
- **Collection Deletion**: Remove collections and scopes

### ✅ Document Operations
- **Document Import**: Import sample conversation and documentation data
- **Document Retrieval**: `cbl-doc get` operations
- **Document Existence**: `cbl-doc exists` checks
- **Document Listing**: `cbl-doc list` operations
- **Document Insertion**: `cbl-doc insert` with duplicate prevention testing
- **Document Upsert**: `cbl-doc upsert` operations
- **Document Removal**: `cbl-doc remove` operations

### ✅ Query and Indexing
- **SQL Queries**: Execute SELECT queries on collections
- **Index Creation**: Create indexes for query optimization
- **Performance Verification**: Query execution with and without indexes

## Test Structure

The test is organized into logical sections:

1. **Initialization Test** - Plugin setup and status
2. **Database Creation Test** - Memory database creation
3. **Schema Test** - Scopes and collections creation
4. **Export/Import Test** - Database structure operations
5. **Collection Management Test** - Deletion operations
6. **Data Import Test** - Sample data import
7. **Document Operations Test** - Full CRUD operations
8. **Query and Indexing Test** - Query performance with indexes
9. **Plugin Closure Test** - Clean shutdown
10. **Database Cleanup Test** - Final cleanup operations

## Running the Tests

### Prerequisites
- Nushell must be installed and available in PATH
- CouchbaseLite plugin must be properly installed
- Write permissions for test data directory

### Execution
```bash
# Make sure the test file is executable
chmod +x tests/cblite_integration_test.nu

# Run the integration tests
./tests/cblite_integration_test.nu
```

### Expected Output
The test will output detailed progress information:
```
🚀 Starting CouchbaseLite Plugin Integration Tests
=================================================

🧪 Testing plugin initialization...
✅ Plugin initialization
✅ Plugin status check

🧪 Testing memory database creation...
✅ Create memory database
✅ Database memory exists

... (additional test sections)

=================================================
🎉 All integration tests passed successfully!

🧹 Cleaning up test files...
✅ Cleanup completed
```

## Test Data

The test creates temporary data in `./test_data/` directory which is automatically cleaned up after test completion. The test data includes:

- **Sample Conversations**: JSON data for testing conversation imports
- **Sample Documentation**: JSON data for testing documentation imports
- **Test Databases**: `memory` and `memory2` databases in test directory

## Error Handling

The test includes comprehensive error handling:

- **Command Failures**: Tests fail gracefully with descriptive error messages
- **Assertion Failures**: Clear indication of which specific assertion failed
- **Cleanup**: Automatic cleanup even if tests fail partway through
- **Status Reporting**: Detailed success/failure reporting for each test section

## Customization

You can modify the test behavior by adjusting these variables in the test file:

- `test_db_name`: Primary test database name (default: "memory")
- `test_db2_name`: Secondary test database name (default: "memory2")
- `test_dir`: Test data directory (default: "./test_data")

## Troubleshooting

If tests fail:

1. **Plugin Not Found**: Ensure the CouchbaseLite plugin is properly installed
2. **Permission Errors**: Check write permissions for test directory
3. **Database Errors**: Verify CouchbaseLite installation and configuration
4. **Command Not Found**: Ensure Nushell is in your PATH

For detailed error information, run the test with verbose output or check the individual command outputs in the test failure messages.
