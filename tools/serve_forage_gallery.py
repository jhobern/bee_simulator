#!/usr/bin/env python3
"""Serve the art chooser locally and persist clicks to bee_forage_choices.json."""

import argparse
from copy import deepcopy
from datetime import datetime, timezone
from functools import partial
from http.server import HTTPServer, SimpleHTTPRequestHandler
import json
import os
from pathlib import Path
import random
import tempfile

ROOT = Path(__file__).resolve().parents[1]
GALLERY = ROOT / "docs" / "forage-gallery"


def images_of(row):
    return row.get("images", [f"{row['id']}-{option}" for option in range(3)])


def new_review(manifest, rng=None):
    rng = rng or random.SystemRandom()
    scenes = list(manifest)
    rng.shuffle(scenes)
    trials = []
    for scene in scenes:
        scene_id = scene["id"]
        order = [1, 2, 3]
        rng.shuffle(order)
        trials.append({
            "id": f"1-{scene_id}", "scene_id": scene_id, "round": 1,
            "order": order, "choice": None, "images": images_of(scene),
        })
    return {"version": 3, "trials": trials, "history": []}


def validate_review(review, manifest):
    if not isinstance(review, dict) or review.get("version") not in (2, 3):
        raise ValueError("Expected a version-2 or version-3 review. Existing data has not been replaced.")
    trials = review.get("trials")
    ids = {row["id"] for row in manifest}
    rounds = 3 if review["version"] == 2 else 1
    if not isinstance(trials, list) or len(trials) != len(ids) * rounds:
        raise ValueError("The saved review does not cover the expected scenes.")
    seen = set()
    for trial in trials:
        if not isinstance(trial, dict):
            raise ValueError("Invalid saved trial.")
        scene, round_index = trial.get("scene_id"), trial.get("round")
        order, choice = trial.get("order"), trial.get("choice")
        if (not isinstance(scene, str) or scene not in ids
                or type(round_index) is not int or round_index not in range(1, rounds + 1)
                or trial.get("id") != f"{round_index}-{scene}"
                or trial["id"] in seen
                or not isinstance(order, list) or any(type(option) is not int for option in order)
                or sorted(order) != [1, 2, 3]
                or (choice not in (None, "mix") and (type(choice) is not int or choice not in order))):
            raise ValueError("Invalid or duplicate saved trial.")
        seen.add(trial["id"])
    if not isinstance(review.get("history"), list):
        raise ValueError("Invalid vote history.")
    if not isinstance(review.get("image_feedback", {}), dict):
        raise ValueError("Invalid image feedback.")
    if not isinstance(review.get("proposal_choices", {}), dict) or not isinstance(review.get("proposal_history", []), list):
        raise ValueError("Invalid proposal review.")
    return review


def single_pass(review):
    if review["version"] == 3:
        return review
    trials = []
    seen = set()
    for original in review["trials"]:
        scene = original["scene_id"]
        if scene in seen:
            continue
        seen.add(scene)
        trial = {**original, "id": f"1-{scene}", "round": 1}
        answers = [t for t in review["trials"] if t["scene_id"] == scene and t["choice"] is not None]
        if answers:
            trial["choice"] = answers[-1]["choice"]
        for entry in review["history"]:
            if entry.get("scene_id") == scene:
                trial["choice"] = entry["option"]
        trials.append(trial)
    return {**review, "version": 3, "trials": trials, "previous_review": deepcopy(review)}


def write_review(path, review):
    with tempfile.NamedTemporaryFile(
        mode="w", dir=path.parent, prefix=".forage-choices-", delete=False
    ) as file:
        temporary = Path(file.name)
        try:
            json.dump(review, file, indent=2)
            file.write("\n")
            file.flush()
            os.fsync(file.fileno())
            file.close()
            temporary.replace(path)
        finally:
            temporary.unlink(missing_ok=True)


class Chooser(SimpleHTTPRequestHandler):
    def __init__(self, *args, choices_path, manifest, **kwargs):
        self.choices_path = choices_path
        self.manifest = manifest
        super().__init__(*args, directory=str(GALLERY), **kwargs)

    def reply(self, status, value):
        data = (json.dumps(value, indent=2) + "\n").encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(data)

    def read_review(self):
        if not self.choices_path.exists():
            review = new_review(self.manifest)
            write_review(self.choices_path, review)
            return review
        review = validate_review(json.loads(self.choices_path.read_text()), self.manifest)
        changed = False
        if review["version"] == 2:
            review = single_pass(review)
            changed = True
        for trial in review["trials"]:
            row = next(row for row in self.manifest if row["id"] == trial["scene_id"])
            current = images_of(row)
            previous = trial.get("images", [f"{row['id']}-{option}" for option in range(3)])
            if previous != current:
                review.setdefault("previous_image_reviews", []).append({
                    "trial_id": trial["id"], "scene_id": row["id"],
                    "images": previous, "choice": trial["choice"],
                    "at": datetime.now(timezone.utc).isoformat(),
                })
                trial["choice"] = None
            if trial.get("images") != current:
                trial["images"] = current
                changed = True
        if changed:
            write_review(self.choices_path, review)
        return review

    def do_GET(self):
        if self.path != "/api/choices":
            return super().do_GET()
        try:
            self.reply(200, self.read_review())
        except (OSError, ValueError, AttributeError) as error:
            self.reply(500, {"error": str(error)})

    def do_POST(self):
        if self.path not in ("/api/vote", "/api/feedback", "/api/proposal-vote"):
            return self.reply(404, {"error": "Unknown endpoint"})
        expected_host = f"127.0.0.1:{self.server.server_port}"
        if self.headers.get("Host") != expected_host:
            return self.reply(403, {"error": "Use the printed 127.0.0.1 URL."})
        if self.headers.get("Origin") not in (None, f"http://{expected_host}"):
            return self.reply(403, {"error": "Only the local chooser can save choices."})
        if self.headers.get("Content-Type") != "application/json":
            return self.reply(415, {"error": "Expected application/json"})
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if not 0 < length < 16384:
                return self.reply(413, {"error": "Invalid payload size"})
            payload = json.loads(self.rfile.read(length))
            review = self.read_review()
            if self.path == "/api/proposal-vote":
                group = next((group for row in self.manifest for group in row.get("proposal_sets", [])
                              if group["id"] == payload.get("set_id")), None)
                if group is None:
                    return self.reply(400, {"error": "Unknown proposal set."})
                if payload.get("images") != group["images"]:
                    return self.reply(409, {"error": "The proposal images changed. Reload before choosing."})
                choice = payload.get("choice")
                if choice != "mix" and choice not in group["images"]:
                    return self.reply(400, {"error": "Unknown proposal image."})
                choices = review.setdefault("proposal_choices", {})
                previous = choices.get(group["id"])
                saved = {"scene_id": group["scene_id"], "images": group["images"], "choice": choice}
                if previous != saved:
                    timestamp = datetime.now(timezone.utc).isoformat()
                    review.setdefault("proposal_history", []).append({
                        "set_id": group["id"], **saved, "previous": previous, "at": timestamp,
                    })
                    choices[group["id"]] = saved
                    review["updated_at"] = timestamp
                    write_review(self.choices_path, review)
                return self.reply(200, saved)
            if self.path == "/api/feedback":
                image_ids = {f"{row['id']}-{option}" for row in self.manifest for option in range(3)}
                image_ids.update(image for row in self.manifest for image in images_of(row))
                image_ids.update(image for row in self.manifest for image in row.get("previous_images", []))
                image_ids.update(image for row in self.manifest for image in row.get("preview_images", []))
                image_ids.update(["BlueGum-r2-1", "BlueGum-r2-2"])
                image_id, note, kind = payload.get("image_id"), payload.get("note"), payload.get("kind")
                if (not isinstance(image_id, str) or image_id not in image_ids
                        or not isinstance(note, str) or len(note) > 4000 or kind not in ("likes", "fixes")):
                    return self.reply(400, {"error": "Unknown image or note longer than 4000 characters."})
                notes = review.setdefault("image_feedback", {})
                image_notes = notes.get(image_id, {})
                if isinstance(image_notes, str):
                    image_notes = {"fixes": image_notes}
                previous = image_notes.get(kind, "")
                if previous != note:
                    timestamp = datetime.now(timezone.utc).isoformat()
                    review.setdefault("feedback_history", []).append({
                        "image_id": image_id, "kind": kind, "note": note, "previous_note": previous, "at": timestamp,
                    })
                    if note:
                        image_notes[kind] = note
                    else:
                        image_notes.pop(kind, None)
                    notes[image_id] = image_notes
                    review["updated_at"] = timestamp
                    write_review(self.choices_path, review)
                return self.reply(200, {"image_id": image_id, "kind": kind, "note": note})
            trial = next((t for t in review["trials"] if t["id"] == payload.get("trial_id")), None)
            choice = payload.get("option")
            if trial is None or (choice != "mix" and (type(choice) is not int or choice not in trial["order"])):
                return self.reply(400, {"error": "Unknown trial or invalid option."})
            legacy_images = [f"{trial['scene_id']}-{option}" for option in range(3)]
            if payload.get("images", legacy_images) != trial["images"]:
                return self.reply(409, {"error": "The artwork changed. Reload before choosing; your notes are preserved."})
            if trial["choice"] != choice:
                timestamp = datetime.now(timezone.utc).isoformat()
                review["history"].append({
                    "trial_id": trial["id"], "scene_id": trial["scene_id"], "round": trial["round"],
                    "displayed_order": trial["order"], "option": choice,
                    "images": trial["images"],
                    "position": None if choice == "mix" else trial["order"].index(choice) + 1,
                    "previous_choice": trial["choice"], "at": timestamp,
                })
                trial["choice"] = choice
                review["updated_at"] = timestamp
                write_review(self.choices_path, review)
            self.reply(200, review)
        except (ValueError, AttributeError) as error:
            self.reply(400, {"error": str(error)})
        except OSError as error:
            self.reply(500, {"error": str(error)})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument("--choices", type=Path, default=ROOT / "bee_forage_choices.json")
    args = parser.parse_args()
    manifest = json.loads((GALLERY / "manifest.json").read_text())
    handler = partial(Chooser, choices_path=args.choices.resolve(), manifest=manifest)
    server = HTTPServer(("127.0.0.1", args.port), handler)
    print(f"Forage chooser: http://127.0.0.1:{server.server_port}", flush=True)
    print(f"Choices: {args.choices.resolve()}", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
