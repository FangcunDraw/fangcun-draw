# E113 Model comparison (issue #429)

Open **AI Generate > Create image > Compare models (A/B)**. Comparison is
off by default. It has no dedicated keyboard shortcut.

## Settings and consent

Both models use the current image service. Model A starts with the configured
model when available. Model B starts with a different choice. An explicit
service list takes precedence. A custom endpoint must supply two image models
before comparison can start. Turning on offline mock offers two labelled
sample groups and never contacts a service.

The two models share the prompt, negative prompt, style, palette, aspect,
reference picture, seed and generation plan. A starts with the panel's
resolution and B starts at 1K. Each model can use a different supported
resolution. The existing service adapter determines the pixel dimensions
or resolution tier sent to the model. The direct OpenAI image adapter
does not send a seed.

Choose one to four images **per model**. Review both model names, both size
choices, the combined image count and planned requests before confirming.
A provider may charge for each request, including automatic retries.
Cancelling the review sends nothing. Cancelling a running order stops
waiting and prevents later rounds. Requests already sent may still be billed.

For a count of three per model in rounds of two, the first round requests
two images from each model and the last round requests one from each.
That is six images in total. A service that accepts batches needs four
planned requests. A service that takes one picture per request needs six.
A short, failed, oversized or timed out response stops later rounds.
Completed previews remain available.

## Results and continuation

The two columns identify each model and show the aspect and size parameters.
The panel identifies whether these values differ. The previews stay aligned
when labels wrap. No comparison result goes into the drawing automatically.

**Use A** or **Use B** restores the chosen group's pictures and settings in
the ordinary gallery. This action sends no request and makes no undo step.
Use the existing gallery commands to insert or replace a picture. Reopen
comparison to revisit the other group or change the selection. The two
model choices and the last comparison stay in memory for the session.
A new approved comparison replaces the last one. Switching to another
service or losing readiness prevents continuation with an unavailable model.

## Implementation and verification

- `ai_model_compare.rs` validates model names, parameters, result IDs and
  selection. Its one-line constructor keeps its 2,000-character limit.
  The panel adapter accepts paragraphs within the existing 4,000-character
  prompt limit and rejects unrelated control characters.
- `ai_image/comparison.rs` keeps draft choices separate from the approved
  settings. `ai_image/rounds.rs` sends each group with the existing request
  builders, retry limits and cancellation checks. Inline pictures, downloaded
  pictures and mock samples carry the originating side.
- `ui/ai_compare.rs` draws the model controls, review summary and previews.
  Visible thumbnails are cached for the lifetime of the comparison.
- The source includes offline request, review, eligibility, partial-result,
  selection and rendering tests. Live provider checks, screenshots, desktop
  and web builds still require verification.

No document format or saved settings schema changes are required. Reverting
the feature removes the session adapter and panel integration. Ordinary
single-model requests and the existing gallery remain independent.
