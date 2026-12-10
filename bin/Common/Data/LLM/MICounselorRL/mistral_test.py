import os
from mistralai.client import Mistral

MODEL = "open-mistral-nemo"

# Key: api_key.txt next to this script (see api_key.example.txt), else the MISTRAL_API_KEY environment variable.
api_key_file = os.path.join(os.path.dirname(os.path.abspath(__file__)), "api_key.txt")
api_key = ""
if os.path.isfile(api_key_file):
    with open(api_key_file, "r", encoding="utf-8") as f:
        api_key = f.read().strip()
if not api_key:
    api_key = os.environ.get("MISTRAL_API_KEY", "").strip()

if not api_key:
    raise RuntimeError(
        "Missing Mistral API key: put it in api_key.txt next to this script, or set MISTRAL_API_KEY."
    )

client = Mistral(api_key=api_key)

messages = [
    {
        "role": "system",
        "content": "You are a helpful assistant. Answer clearly and concisely."
    }
]

print("Mistral terminal chat")
print("Type 'exit' or 'quit' to stop.\n")

while True:
    user_input = input("You: ").strip()

    if user_input.lower() in {"exit", "quit"}:
        print("Bye!")
        break

    if not user_input:
        continue

    messages.append({"role": "user", "content": user_input})

    try:
        response = client.chat.complete(
            model=MODEL,
            messages=messages,
        )

        assistant_reply = response.choices[0].message.content
        print(f"\nMistral: {assistant_reply}\n")

        messages.append({
            "role": "assistant",
            "content": assistant_reply
        })

    except Exception as e:
        print(f"\nError: {e}\n")