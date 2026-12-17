Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehendmedical__polly__transcribe.medical-dictation-in-british-english-rejected comprehendmedical__polly__transcribe.medical-dictation-transcript-links-metformin-dosage-and-e11-code
Issue-Key: comprehendmedical__polly__transcribe.medical-dictation-in-british-english-rejected|run#15|AssertionError|assert got == ("BadRequestException", _REFUSED), f"en-GB medical job refused with {got!r}"
Issue-Key: comprehendmedical__polly__transcribe.medical-dictation-transcript-links-metformin-dosage-and-e11-code|run#29|AssertionError|assert needed in words, f"{needed!r} missing from the transcript words {words!r}"
Issue-Finder-Service: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Trace-Services: com.amazonaws.comprehendmedical#ComprehendMedical_20181030 com.amazonaws.polly#Parrot_v1 com.amazonaws.transcribe#Transcribe
Issue-Commit: 3788fd3a40633bb321950c4849a397654842048a

# transcribe medical transcription: 2 net-new causes — the non-en-US refusal message is emulator-authored, and a COMPLETED medical job serves an empty transcript

> _Note: this issue was identified against the code base at commit `3788fd3a40633bb321950c4849a397654842048a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartMedicalTranscriptionJob

## Description
Two distinct root causes on the Amazon Transcribe medical-transcription path, both reached from the Polly -> S3 -> Transcribe -> Comprehend Medical pipeline checks. Both are defects of the transcribe emulator; Polly, S3 and Comprehend Medical answered correctly in these runs.

Cause 1 of 2: StartMedicalTranscriptionJob refuses a non-en-US LanguageCode with the right error class but the wrong message text.
AWS: Smithy (services/service-com-amazonaws-transcribe-transcribe/smithy-model/com-amazonaws-transcribe-transcribe.json) documents StartMedicalTranscriptionJobRequest.LanguageCode as "US English (en-US) is the only valid value for medical transcription jobs. Any other value you enter for language code results in a BadRequestException error", and binds BadRequestException (client, HTTP 400) to the operation. The recorded refusal is HTTP 400, Code BadRequestException, Message "Medical transcription isn't supported in this language. Check the list of supported languages and try your request again." — that whole sentence is fixed text for this error class; it carries no value taken from the request or from state.
Emulator: same status and same Code, but the Message is "en-US is the only valid LanguageCode for a medical transcription job. Correct your request and try again." — emulator-authored prose that paraphrases the model's documentation instead of reproducing AWS's sentence.
Why: a client that branches on, logs, or asserts the refusal text (and every SDK surfaces Message verbatim) sees a message AWS never emits; operators matching the documented sentence in alerting or retry logic do not match it against the emulator, and a conformance assertion on the refusal fails even though the request was correctly refused.
Fix: the refusal that StartMedicalTranscriptionJob's handler/validation raises for a LanguageCode other than en-US, in services/service-com-amazonaws-transcribe-transcribe/src/ops/start_medical_transcription_job.rs — the message constant only, the status and Code are already right. The rest of that check passed: no job was created, reading the refused name answered BadRequestException with the absent-job sentence, and no output object was written.
Traces: comprehendmedical__polly__transcribe.medical-dictation-in-british-english-rejected.

Cause 2 of 2: a medical transcription job that reaches COMPLETED serves a transcript document whose transcript text is empty, so the job transcribes no words from its media.
AWS: recorded behavior only — the model types Transcript.TranscriptFileUri but does not describe the document's contents. The recording shows a PRIMARYCARE DICTATION job over a 16 kHz mono WAV of synthesised speech completing and writing a transcript document at the requested OutputKey whose results.transcripts[0].transcript is the spoken sentence, so the spoken words (here metformin, diabetes, twice, daily) appear in it.
Emulator: the job does reach COMPLETED and the document is written and readable at the requested key, but results.transcripts[0].transcript is empty — the check tokenised it to the empty word list [] and the first required word was absent ('metformin' missing from the transcript words []).
Why: the whole speech-to-text leg produces nothing. Any client that feeds a medical transcript into downstream analysis — here Comprehend Medical InferRxNorm / InferICD10CM, which can then return no entities at all — sees a successful job with no content, which is indistinguishable from a silent recording and cannot be detected by checking TranscriptionJobStatus.
Fix: the completion path that renders a medical job's transcript document — the transcript it synthesises from the stored media (the medical job's completion/transcript-document production in services/service-com-amazonaws-transcribe-transcribe/src/ops/start_medical_transcription_job.rs and the crate's job-settlement state), not the S3 object write, which succeeded. Related open issues describe the same empty-transcript shape on the non-medical batch path and the object S3 serves for it — 20261118T015953Z-transcribe-a-completed-transcription-job-serves-a-transcript-document.md, 20261202T055602Z-s3-getobject-returns-the-completed-job-s-transcript-document.md and 20261125T014745Z-s3-getobject-serves-the-transcribe-transcript-document-with.md — none of them covers the medical-transcription job family reached here, so this cause is filed separately; fixing the medical path may share their root cause.
Traces: comprehendmedical__polly__transcribe.medical-dictation-transcript-links-metformin-dosage-and-e11-code.

## Evidence
Cause 1 — check comprehendmedical__polly__transcribe.medical-dictation-in-british-english-rejected, assertion at line 147:
  expected: ("BadRequestException", "Medical transcription isn't supported in this language. Check the list of supported languages and try your request again.")
  actual:   ('BadRequestException', 'en-US is the only valid LanguageCode for a medical transcription job. Correct your request and try again.')
  Status and Code match; only the Message diverges. Smithy: StartMedicalTranscriptionJobRequest.LanguageCode doc — "US English (en-US) is the only valid value for medical transcription jobs. Any other value you enter for language code results in a BadRequestException error"; errors include BadRequestException (client, httpError 400).

Cause 2 — check comprehendmedical__polly__transcribe.medical-dictation-transcript-links-metformin-dosage-and-e11-code, assertion at line 200:
  AssertionError: 'metformin' missing from the transcript words []
  The job reached COMPLETED and the transcript document was fetched from the requested output key, but results.transcripts[0].transcript tokenised to the empty list, i.e. the document holds no transcribed words. Expected the spoken sentence ("Patient takes metformin 500 milligrams twice daily for type 2 diabetes."), so that at least metformin, diabetes, twice and daily appear in results.transcripts[0].transcript.

## Steps to Reproduce
Cause 1:
1. Synthesise any audio and place it in S3 (or use any valid media URI).
2. Call StartMedicalTranscriptionJob with LanguageCode="en-GB", MediaFormat="wav", Media.MediaFileUri pointing at that object, OutputBucketName/OutputKey set, Specialty="PRIMARYCARE", Type="DICTATION".
3. Observe the ClientError: Code is BadRequestException (correct) but Message is "en-US is the only valid LanguageCode for a medical transcription job. Correct your request and try again." instead of "Medical transcription isn't supported in this language. Check the list of supported languages and try your request again."

Cause 2:
1. Synthesise speech with Polly (OutputFormat=pcm, SampleRate=16000) for "Patient takes metformin 500 milligrams twice daily" and "for type 2 diabetes.", splice into a 16 kHz mono WAV and PutObject it to a bucket.
2. Call StartMedicalTranscriptionJob with LanguageCode="en-US", MediaFormat="wav", MediaSampleRateHertz=16000, Media.MediaFileUri=s3://<bucket>/in/dictation.wav, OutputBucketName=<bucket>, OutputKey="out/dictation-transcript.json", Specialty="PRIMARYCARE", Type="DICTATION".
3. Poll GetMedicalTranscriptionJob until COMPLETED, then GetObject the output key and read results.transcripts[0].transcript.
4. Observe it holds no transcribed words — the spoken words (metformin, diabetes, twice, daily) are absent.
