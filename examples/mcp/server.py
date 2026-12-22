"""An MCP server over stdio. Install the SDK with: pip install mcp"""

from mcp.server.fastmcp import FastMCP

mcp = FastMCP("exemplo")


@mcp.tool()
def add(a: int, b: int) -> str:
    """Adds two numbers."""
    return str(a + b)


if __name__ == "__main__":
    mcp.run()
